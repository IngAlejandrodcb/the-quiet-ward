//! CPU path tracer that shoots the film. Same sets, materials and lights as the game.
pub mod bvh;
pub mod denoise;
pub mod post;
pub mod render;
pub mod shade;
pub mod temporal;
pub use render::{Buffers, Opts, Tracer, render};
