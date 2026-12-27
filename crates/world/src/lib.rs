//! The Quiet Ward: everything that exists in the asylum, shared by the film renderer and the game.
//! Units are metres, Y is up, right-handed. Colours are linear unless stated.
pub mod cache;
pub mod geom;
pub mod material;
pub mod noise;
pub mod props;
pub mod scene;
pub mod film;
pub mod sets;
pub mod signs;
pub mod tex;

pub use geom::{Mesh, Vertex};
pub use glam::{Affine3A, EulerRot, Mat3, Mat4, Quat, Vec2, Vec3, Vec3A, Vec4, vec2, vec3, vec4};
pub use material::{Kind, Layer, M, Material};
pub use scene::*;
pub use tex::{T, TexSet};
