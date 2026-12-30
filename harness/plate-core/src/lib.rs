//! Painting and arranging on the plate. Built once for WebAssembly: the browser runs it while a person paints, and the
//! engine runs the very same file for the agent. `../studio3d/plate/core.mjs` is the other half of the interface in `wasm.rs`.

pub mod geo;
pub mod pack;
pub mod paint;
#[cfg(target_arch = "wasm32")]
mod wasm;
