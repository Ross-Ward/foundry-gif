//! # foundry-gif
//!
//! From-scratch animated **GIF89a** writer with our own **LZW** compressor in pure, zero-dependency
//! Rust that also compiles to WebAssembly. Part of the Foundry Tools engines — the encoder behind the
//! in-browser GIF Maker. 3-3-2 quantizer + 256-colour global palette + NETSCAPE2.0 looping.
//!
//! A matching LZW decoder is included and used to self-verify the encoder. Note the GIF LZW quirk:
//! the decoder grows its code width one step *before* the encoder (at `2^n − 1`) because it builds its
//! table one entry behind.
//!
//! ```
//! // a 2x2 RGBA frame -> a valid GIF89a
//! let px = vec![255,0,0,255, 0,255,0,255, 0,0,255,255, 255,255,0,255];
//! let gif = foundry_gif::encode(2, 2, &[foundry_gif::Frame { pixels: px, delay_ms: 100 }], 0);
//! assert_eq!(&gif[0..6], b"GIF89a");
//! ```

#![forbid(unsafe_code)]

use std::collections::HashMap;

/// One animation frame: row-major RGBA pixels + display delay in milliseconds.
pub struct Frame {
    pub pixels: Vec<u8>,
    pub delay_ms: u16,
}

/// 256-entry 3-3-2 RGB palette.
fn palette_332() -> Vec<[u8; 3]> {
    (0..256u16)
        .map(|i| {
            let r = (((i >> 5) & 7) as u32 * 255 / 7) as u8;
            let g = (((i >> 2) & 7) as u32 * 255 / 7) as u8;
            let b = ((i & 3) as u32 * 255 / 3) as u8;
            [r, g, b]
        })
        .collect()
}
#[inline]
fn quant(r: u8, g: u8, b: u8) -> u8 {
    ((r >> 5) << 5) | ((g >> 5) << 2) | (b >> 6)
}

struct BitWriter {
    out: Vec<u8>,
    cur: u32,
    bits: u32,
}
impl BitWriter {
    fn new() -> Self { BitWriter { out: Vec::new(), cur: 0, bits: 0 } }
    fn emit(&mut self, code: u32, size: u32) {
        self.cur |= code << self.bits;
        self.bits += size;
        while self.bits >= 8 {
            self.out.push((self.cur & 0xFF) as u8);
            self.cur >>= 8;
            self.bits -= 8;
        }
    }
    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 { self.out.push((self.cur & 0xFF) as u8); }
        self.out
    }
}

/// LZW-compress GIF index data with `min_code` bits per pixel (8 for 256 colours).
pub fn lzw_encode(indices: &[u8], min_code: u32) -> Vec<u8> {
    let clear = 1u32 << min_code;
    let eoi = clear + 1;
    let mut w = BitWriter::new();
    let mut dict: HashMap<(u32, u8), u32> = HashMap::new();
    let mut next = eoi + 1;
    let mut code_size = min_code + 1;

    w.emit(clear, code_size);
    if indices.is_empty() {
        w.emit(eoi, code_size);
        return w.finish();
    }
    let mut prefix = indices[0] as u32; // roots: code == value
    for &k in &indices[1..] {
        if let Some(&c) = dict.get(&(prefix, k)) {
            prefix = c;
        } else {
            w.emit(prefix, code_size);
            dict.insert((prefix, k), next);
            next += 1;
            if next == (1 << code_size) && code_size < 12 {
                code_size += 1;
            }
            if next >= 4096 {
                w.emit(clear, code_size);
                dict.clear();
                next = eoi + 1;
                code_size = min_code + 1;
            }
            prefix = k as u32;
        }
    }
    w.emit(prefix, code_size);
    w.emit(eoi, code_size);
    w.finish()
}

/// Matching LZW decoder (primarily for self-verification).
pub fn lzw_decode(data: &[u8], min_code: u32) -> Vec<u8> {
    let clear = 1usize << min_code;
    let eoi = clear + 1;
    let mut code_size = min_code + 1;
    let mut bit_pos = 0usize;
    let read = |bit_pos: &mut usize, size: u32| -> u32 {
        let mut c = 0u32;
        for i in 0..size {
            let byte = data.get(*bit_pos >> 3).copied().unwrap_or(0) as u32;
            c |= ((byte >> (*bit_pos & 7)) & 1) << i;
            *bit_pos += 1;
        }
        c
    };
    let reset = || -> Vec<Vec<u8>> {
        let mut d: Vec<Vec<u8>> = (0..clear).map(|i| vec![i as u8]).collect();
        d.push(Vec::new()); // clear placeholder
        d.push(Vec::new()); // eoi placeholder
        d
    };
    let mut dict = reset();
    let mut next = eoi + 1;
    let mut out: Vec<u8> = Vec::new();
    let mut prev: Option<Vec<u8>> = None;

    loop {
        if bit_pos + code_size as usize > data.len() * 8 { break; }
        let code = read(&mut bit_pos, code_size) as usize;
        if code == clear {
            dict = reset();
            next = eoi + 1;
            code_size = min_code + 1;
            prev = None;
            continue;
        }
        if code == eoi { break; }
        let entry: Vec<u8> = if code < dict.len() && !(dict[code].is_empty() && code != 0) {
            dict[code].clone()
        } else if let Some(p) = &prev {
            let mut e = p.clone();
            e.push(p[0]);
            e
        } else {
            break;
        };
        out.extend_from_slice(&entry);
        if let Some(p) = prev {
            let mut ne = p;
            ne.push(entry[0]);
            dict.push(ne);
            next += 1;
            // decoder grows one step EARLY (2^n - 1), being one entry behind the encoder
            if next == (1 << code_size) - 1 && code_size < 12 {
                code_size += 1;
            }
        }
        prev = Some(entry);
    }
    out
}

/// Encode RGBA frames into an animated GIF89a (`loop_count` 0 = loop forever).
pub fn encode(width: u16, height: u16, frames: &[Frame], loop_count: u16) -> Vec<u8> {
    let pal = palette_332();
    let mut b: Vec<u8> = Vec::new();
    b.extend_from_slice(b"GIF89a");
    // logical screen descriptor
    b.extend_from_slice(&width.to_le_bytes());
    b.extend_from_slice(&height.to_le_bytes());
    b.push(0xF7); // GCT present, 256 colours
    b.push(0); // background
    b.push(0); // pixel aspect ratio
    for c in &pal { b.extend_from_slice(c); }
    // NETSCAPE2.0 looping extension
    b.extend_from_slice(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01");
    b.extend_from_slice(&loop_count.to_le_bytes());
    b.push(0x00);

    for f in frames {
        let delay = (f.delay_ms / 10) as u16; // 1/100 s
        // graphic control extension
        b.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00]);
        b.extend_from_slice(&delay.to_le_bytes());
        b.extend_from_slice(&[0x00, 0x00]);
        // image descriptor
        b.push(0x2C);
        b.extend_from_slice(&0u16.to_le_bytes()); // left
        b.extend_from_slice(&0u16.to_le_bytes()); // top
        b.extend_from_slice(&width.to_le_bytes());
        b.extend_from_slice(&height.to_le_bytes());
        b.push(0x00);
        // indices
        let n = width as usize * height as usize;
        let mut idx = vec![0u8; n];
        for p in 0..n {
            let o = p * 4;
            idx[p] = quant(f.pixels[o], f.pixels[o + 1], f.pixels[o + 2]);
        }
        b.push(8); // min code size
        let lzw = lzw_encode(&idx, 8);
        for chunk in lzw.chunks(255) {
            b.push(chunk.len() as u8);
            b.extend_from_slice(chunk);
        }
        b.push(0x00);
    }
    b.push(0x3B); // trailer
    b
}

/// WebAssembly bindings (only built for wasm32).
#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::Frame;
    use wasm_bindgen::prelude::*;

    /// Encode a single RGBA frame into a (still) GIF89a.
    #[wasm_bindgen]
    pub fn gif_single(width: u16, height: u16, rgba: Vec<u8>, delay_ms: u16) -> Vec<u8> {
        super::encode(width, height, &[Frame { pixels: rgba, delay_ms }], 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(seq: &[u8]) -> bool {
        let enc = lzw_encode(seq, 8);
        let dec = lzw_decode(&enc, 8);
        dec == seq
    }

    #[test]
    fn lzw_roundtrips_incl_growth_and_reset() {
        assert!(roundtrip(&[1, 2, 3, 1, 2, 3, 1, 2, 3, 4, 4, 4]));
        let varied: Vec<u8> = (0..5000u32).map(|i| ((i * 7 + (i >> 2)) & 255) as u8).collect();
        assert!(roundtrip(&varied), "5000 varied");
        let reset: Vec<u8> = (0..6000u32).map(|i| (i % 17) as u8).collect();
        assert!(roundtrip(&reset), "6000 forces dict reset");
        let constant = vec![0u8; 3000];
        assert!(roundtrip(&constant), "constant run");
        let mixed: Vec<u8> = (0..10000u32).map(|i| ((i * i) & 255) as u8).collect();
        assert!(roundtrip(&mixed), "10000 mixed");
    }

    #[test]
    fn gif_structure() {
        let px = vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255];
        let gif = encode(2, 2, &[Frame { pixels: px, delay_ms: 100 }], 0);
        assert_eq!(&gif[0..6], b"GIF89a");
        assert_eq!(u16::from_le_bytes([gif[6], gif[7]]), 2); // width
        assert_eq!(u16::from_le_bytes([gif[8], gif[9]]), 2); // height
        assert_ne!(gif[10] & 0x80, 0); // global colour table flag
        assert_eq!(*gif.last().unwrap(), 0x3B); // trailer
        // contains the NETSCAPE loop block
        assert!(gif.windows(11).any(|w| w == b"NETSCAPE2.0"));
    }

    #[test]
    fn two_frames_two_image_descriptors() {
        let px = vec![0u8; 16];
        let gif = encode(2, 2, &[Frame { pixels: px.clone(), delay_ms: 50 }, Frame { pixels: px, delay_ms: 50 }], 0);
        let descriptors = gif.iter().filter(|&&x| x == 0x2C).count();
        assert!(descriptors >= 2);
    }
}
