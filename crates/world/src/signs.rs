//! Lettered things: one 0..1 atlas (`T::Signs`) for door numbers, enamel signs and notices.
use crate::tex::*;

pub fn build() -> TexSet {
    TexSet::build(1024, 0.002, |_| Px { c: glam::Vec3::splat(0.7), r: 0.4, h: 0.5 })
}
