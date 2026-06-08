<p align="center"><img src="logo.svg" width="96" height="96" alt="foundry-gif"></p>

<h1 align="center">foundry-gif</h1>

<p align="center">From-scratch animated <b>GIF89a</b> writer with <b>LZW</b> compression in pure, zero-dependency Rust — also compiles to WebAssembly.</p>

<p align="center">
  <img alt="License" src="https://img.shields.io/badge/license-MIT-blue">
  <img alt="Dependencies" src="https://img.shields.io/badge/dependencies-0-brightgreen">
  <img alt="Rust" src="https://img.shields.io/badge/rust-stable-orange">
  <img alt="WASM" src="https://img.shields.io/badge/wasm-ready-654ff0">
  <img alt="Tests" src="https://img.shields.io/badge/tests-passing-success">
</p>



---

Part of the **Foundry Tools** engines: the encoder behind the in-browser GIF Maker. Hand-written LZW
(variable-width codes, clear/EOI, dictionary reset), a 3-3-2 quantizer + 256-colour global palette,
and NETSCAPE2.0 looping. Ships a matching LZW **decoder** used to self-verify. `#![forbid(unsafe_code)]`.

> GIF LZW quirk handled correctly: the decoder grows its code width one step *before* the encoder
> (at `2^n − 1`), because it builds its table one entry behind.

## Use it (Rust)
```rust
use foundry_gif::{encode, Frame};
let red = vec![255,0,0,255, 0,255,0,255, 0,0,255,255, 255,255,0,255]; // 2x2 RGBA
let gif = encode(2, 2, &[Frame { pixels: red, delay_ms: 120 }], 0);   // loop forever
assert_eq!(&gif[0..6], b"GIF89a");
```

## Use it (WebAssembly)
```bash
wasm-pack build --target web --release
```
```js
import init, { gif_single } from "./pkg/foundry_gif.js";
await init();
const bytes = gif_single(width, height, rgbaUint8Array, 100); // -> Uint8Array (GIF)
```

## Test
```bash
cargo test   # LZW encode→decode round-trips incl. code-size growth + dict reset; GIF structure
```

## License
MIT © Ross Ward
