//! The material library. A material is a texture set, optionally with a second set showing
//! through a world-space mask (paint peeling to plaster, rust through enamel), plus wetness and grime.
use crate::tex::T;
use glam::{Vec3, vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Solid,
    /// Thin pane: mostly transmits, Fresnel reflection. Put it in objects with `vis::NO_SHADOW`.
    Glass,
    /// Still black water with procedural ripples driven by `Frame::ripple`.
    Water,
    /// Shows the frame's `screen` image (the CRT), uv 0..1.
    Screen,
    /// Solid with a soft grazing sheen (cotton, wool).
    Cloth,
}

/// A second texture revealed by a world-space noise mask.
#[derive(Clone, Copy, Debug)]
pub struct Layer {
    pub tex: T,
    /// Texture repeats per metre.
    pub uv: f32,
    pub tint: Vec3,
    /// Fraction of the surface covered, 0..1.
    pub amount: f32,
    /// Mask blobs per metre.
    pub scale: f32,
    /// Edge hardness: 1 soft stain, 30 chipped paint.
    pub sharp: f32,
    /// Extra coverage near the floor (damp rising), 0..1, fading out by about 1.2 m.
    pub low: f32,
    /// Thickness in metres of the top coat at the mask edge: drives the lit lip of peeling paint.
    pub lip: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Material {
    pub tex: T,
    pub uv: f32,
    pub tint: Vec3,
    pub over: Option<Layer>,
    pub rough_mul: f32,
    pub rough_add: f32,
    pub metal: f32,
    /// Normal map strength.
    pub bump: f32,
    /// Emitted radiance (W/sr/m2, arbitrary exposure units; a dead-white wall in torchlight is about 1).
    pub emit: Vec3,
    pub kind: Kind,
    /// Standing-water coverage on upward faces, 0..1.
    pub wet: f32,
    /// Dirt: darkens near floors and in noise blotches, 0..1.
    pub grime: f32,
}

pub const BASE: Material = Material {
    tex: T::Flat,
    uv: 1.0,
    tint: Vec3::ONE,
    over: None,
    rough_mul: 1.0,
    rough_add: 0.0,
    metal: 0.0,
    bump: 1.0,
    emit: Vec3::ZERO,
    kind: Kind::Solid,
    wet: 0.0,
    grime: 0.25,
};
pub const LAYER: Layer = Layer { tex: T::Plaster, uv: 0.5, tint: Vec3::ONE, amount: 0.3, scale: 1.0, sharp: 18.0, low: 0.2, lip: 0.0012 };

macro_rules! materials {
    ($($(#[$d:meta])* $id:ident = $e:expr;)*) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u16)]
        pub enum M { #[default] $($(#[$d])* $id,)* }
        pub const ALL: &[M] = &[$(M::$id,)*];
        /// Indexed by `M as usize`.
        pub fn library() -> Vec<Material> { vec![$($e,)*] }
    };
}

materials! {
    /// Neutral grey, for tests.
    Grey = Material { tint: vec3(0.5, 0.5, 0.5), ..BASE };
    // ---- walls and ceilings
    /// Institutional green gloss paint, dado height, peeling to plaster.
    PaintGreen = Material { tex: T::Paint, uv: 0.5, tint: vec3(0.30, 0.42, 0.33), over: Some(Layer { tex: T::Plaster, amount: 0.34, scale: 1.3, low: 0.35, ..LAYER }), grime: 0.6, ..BASE };
    /// Cream paint above the dado, flaking.
    PaintCream = Material { tex: T::Paint, uv: 0.5, tint: vec3(0.68, 0.62, 0.48), over: Some(Layer { tex: T::Plaster, amount: 0.30, scale: 0.9, low: 0.0, ..LAYER }), grime: 0.5, ..BASE };
    /// Pale blue paint (ward).
    PaintBlue = Material { tex: T::Paint, uv: 0.5, tint: vec3(0.36, 0.46, 0.52), over: Some(Layer { tex: T::Plaster, amount: 0.36, scale: 1.1, low: 0.3, ..LAYER }), grime: 0.55, ..BASE };
    /// Ceiling: water-stained, blistered white.
    Ceiling = Material { tex: T::Paint, uv: 0.4, tint: vec3(0.62, 0.58, 0.50), over: Some(Layer { tex: T::Plaster, tint: vec3(0.62, 0.50, 0.38), amount: 0.42, scale: 0.6, low: 0.0, ..LAYER }), grime: 0.5, ..BASE };
    Plaster = Material { tex: T::Plaster, uv: 0.5, tint: vec3(0.85, 0.80, 0.72), grime: 0.6, ..BASE };
    Brick = Material { tex: T::Brick, uv: 0.5, grime: 0.6, bump: 1.2, ..BASE };
    /// Glazed white wall tile, grubby grout.
    TileWhite = Material { tex: T::WallTile, uv: 1.0, tint: vec3(0.78, 0.80, 0.74), grime: 0.6, ..BASE };
    TileGreen = Material { tex: T::WallTile, uv: 1.0, tint: vec3(0.30, 0.46, 0.38), grime: 0.6, ..BASE };
    /// Poured concrete.
    Concrete = Material { tex: T::Concrete, uv: 0.4, grime: 0.5, ..BASE };
    // ---- floors
    /// Black and cream checker linoleum, wet in places.
    Checker = Material { tex: T::Checker, uv: 0.8333, wet: 0.35, grime: 0.7, ..BASE };
    /// Worn green lino.
    Lino = Material { tex: T::Lino, uv: 0.5, tint: vec3(0.42, 0.44, 0.34), wet: 0.42, grime: 0.7, ..BASE };
    /// Small mosaic floor tile (hydrotherapy), wet.
    FloorTile = Material { tex: T::Mosaic, uv: 1.0, tint: vec3(0.70, 0.72, 0.66), wet: 0.6, grime: 0.7, ..BASE };
    Floorboards = Material { tex: T::Wood, uv: 0.5, tint: vec3(0.55, 0.45, 0.36), wet: 0.1, grime: 0.6, ..BASE };
    /// Outdoor ground: mud, gravel, wet leaves.
    Ground = Material { tex: T::Dirt, uv: 0.4, wet: 0.45, grime: 0.0, bump: 1.4, ..BASE };
    // ---- wood, metal, enamel
    /// Dark varnished door and desk wood.
    WoodDark = Material { tex: T::Wood, uv: 0.7, tint: vec3(0.42, 0.27, 0.17), rough_mul: 0.75, grime: 0.4, ..BASE };
    /// White-painted wood, chipped.
    WoodPainted = Material { tex: T::Paint, uv: 0.8, tint: vec3(0.66, 0.65, 0.58), over: Some(Layer { tex: T::Wood, uv: 0.8, tint: vec3(0.45, 0.34, 0.25), amount: 0.25, scale: 3.0, sharp: 26.0, low: 0.25, lip: 0.0008 }), grime: 0.5, ..BASE };
    /// Rusted iron.
    Rust = Material { tex: T::Rust, uv: 0.8, metal: 0.25, ..BASE };
    /// White enamel over iron, chipped to rust: beds, tubs, lamp shades.
    Enamel = Material { tex: T::Enamel, uv: 0.8, tint: vec3(0.78, 0.77, 0.70), over: Some(Layer { tex: T::Rust, uv: 1.2, amount: 0.24, scale: 4.0, sharp: 24.0, low: 0.1, lip: 0.0006, ..LAYER }), grime: 0.45, ..BASE };
    /// Dull bare steel.
    Steel = Material { tex: T::Steel, uv: 1.0, tint: vec3(0.56, 0.56, 0.54), metal: 1.0, grime: 0.3, ..BASE };
    /// Tarnished chrome.
    Chrome = Material { tex: T::Steel, uv: 1.0, tint: vec3(0.75, 0.74, 0.72), metal: 1.0, rough_mul: 0.35, grime: 0.3, ..BASE };
    Brass = Material { tex: T::Steel, uv: 1.0, tint: vec3(0.70, 0.52, 0.26), metal: 1.0, rough_mul: 0.8, grime: 0.4, ..BASE };
    /// Green-grey hammered paint on machinery and radiators.
    MetalPaint = Material { tex: T::Enamel, uv: 0.8, tint: vec3(0.34, 0.38, 0.33), over: Some(Layer { tex: T::Rust, uv: 1.2, amount: 0.3, scale: 3.0, sharp: 24.0, low: 0.2, lip: 0.0006, ..LAYER }), grime: 0.4, ..BASE };
    // ---- soft and small
    /// Old cotton sheet, yellowed.
    Sheet = Material { tex: T::Cloth, uv: 2.0, tint: vec3(0.74, 0.70, 0.60), kind: Kind::Cloth, grime: 0.35, ..BASE };
    /// Striped ticking mattress, stained.
    Mattress = Material { tex: T::Ticking, uv: 1.2, tint: vec3(0.72, 0.68, 0.58), kind: Kind::Cloth, grime: 0.6, ..BASE };
    /// Black vinyl/leather: wheelchair seats, straps.
    Leather = Material { tex: T::Leather, uv: 2.0, tint: vec3(0.09, 0.07, 0.06), grime: 0.2, ..BASE };
    Rubber = Material { tint: vec3(0.03, 0.03, 0.03), rough_mul: 1.0, ..BASE };
    /// Dark wool or felt: the figure, the explorer's coat.
    ClothDark = Material { tex: T::Cloth, uv: 2.0, tint: vec3(0.035, 0.035, 0.04), kind: Kind::Cloth, ..BASE };
    /// Loose typed paper, uv 0..1 across the sheet times uv scale.
    Paper = Material { tex: T::Paper, uv: 1.0, tint: vec3(0.80, 0.75, 0.62), grime: 0.3, ..BASE };
    /// Fallen paint and plaster crumbs.
    FlakeGreen = Material { tex: T::Paint, uv: 0.5, tint: vec3(0.30, 0.42, 0.33), grime: 0.2, ..BASE };
    FlakeCream = Material { tex: T::Paint, uv: 0.5, tint: vec3(0.68, 0.62, 0.48), grime: 0.2, ..BASE };
    /// Enamel signs and notices; uv addresses the `signs` atlas 0..1.
    Sign = Material { tex: T::Signs, uv: 1.0, grime: 0.35, ..BASE };
    /// Dead leaves and dry grass.
    Leaf = Material { tex: T::Paper, uv: 3.0, tint: vec3(0.20, 0.13, 0.07), ..BASE };
    Grass = Material { tint: vec3(0.10, 0.11, 0.055), rough_mul: 1.0, ..BASE };
    Bark = Material { tex: T::Wood, uv: 1.0, tint: vec3(0.16, 0.13, 0.11), bump: 2.0, ..BASE };
    // ---- glass, water, light
    Glass = Material { tint: vec3(0.92, 0.95, 0.93), rough_mul: 0.1, kind: Kind::Glass, ..BASE };
    Water = Material { tint: vec3(0.01, 0.014, 0.012), rough_mul: 0.05, kind: Kind::Water, grime: 0.0, ..BASE };
    /// The CRT picture.
    Screen = Material { rough_mul: 0.12, tint: vec3(0.02, 0.02, 0.02), kind: Kind::Screen, grime: 0.0, ..BASE };
    /// Dark moulded plastic (TV shell, bakelite switches).
    Bakelite = Material { tint: vec3(0.05, 0.035, 0.025), rough_mul: 0.45, ..BASE };
    /// Lit lamp glass. Emission is scaled by the light named like the object (see `Object::glow`).
    BulbWarm = Material { emit: vec3(30.0, 19.0, 9.0), ..BASE };
    BulbCold = Material { emit: vec3(16.0, 19.0, 18.0), ..BASE };
    /// Moonlit frosted window seen from inside.
    SkyGlow = Material { emit: vec3(0.05, 0.075, 0.11), ..BASE };
    /// Pure black, no reflection: voids.
    Void = Material { tint: vec3(0.0, 0.0, 0.0), rough_mul: 1.0, grime: 0.0, ..BASE };
    // ---- outside
    /// Weathered limestone dressings.
    Stone = Material { tex: T::Concrete, uv: 0.4, tint: vec3(1.05, 0.98, 0.84), grime: 0.7, ..BASE };
    /// Wet roofing slate.
    Slate = Material { tex: T::Concrete, uv: 0.9, tint: vec3(0.20, 0.22, 0.26), rough_mul: 0.55, grime: 0.3, ..BASE };
    // ---- the clean 1962 hospital (final scene)
    CleanWall = Material { tex: T::Paint, uv: 0.5, tint: vec3(0.72, 0.76, 0.70), bump: 0.4, grime: 0.05, ..BASE };
    CleanGreen = Material { tex: T::Paint, uv: 0.5, tint: vec3(0.40, 0.54, 0.45), bump: 0.4, grime: 0.04, ..BASE };
    CleanWood = Material { tex: T::Enamel, uv: 0.5, tint: vec3(0.80, 0.80, 0.75), bump: 0.4, grime: 0.03, ..BASE };
    CleanFloor = Material { tex: T::Lino, uv: 0.5, tint: vec3(0.55, 0.60, 0.54), rough_mul: 0.45, bump: 0.3, grime: 0.05, ..BASE };
    CleanSheet = Material { tex: T::Cloth, uv: 2.0, tint: vec3(0.86, 0.86, 0.84), kind: Kind::Cloth, grime: 0.0, ..BASE };
}
