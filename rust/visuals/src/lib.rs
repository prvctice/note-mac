//! Portable visual computation shared by NOTE's native and browser hosts.
//!
//! These typed models own numerical state. Renderers, textures, host handles,
//! platform callbacks and the WebAssembly ABI remain outside this crate.

pub mod quality;
pub mod water;
