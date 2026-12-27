//! What a set is made of, and what changes from frame to frame.
use crate::geom::Mesh;
use glam::{Affine3A, Quat, Vec3, vec3};

/// Which rays see an object. Mirrors that show something the room does not are just this flag.
pub mod vis {
    pub const CAMERA: u8 = 1;
    pub const SHADOW: u8 = 2;
    /// Seen in water, mirrors, wet floors and glass.
    pub const REFLECT: u8 = 4;
    pub const GI: u8 = 8;
    pub const ALL: u8 = 15;
    pub const NO_SHADOW: u8 = CAMERA | REFLECT;
    /// Only exists in reflections.
    pub const MIRROR_ONLY: u8 = REFLECT;
    pub const HIDDEN: u8 = 0;
    /// Renderer-internal: solid matter of the world that only reflections show.
    pub const MIRROR_WORLD: u8 = 16;
}

pub type MeshId = usize;

#[derive(Clone, Debug)]
pub struct Object {
    /// Unique for anything the film or the game needs to move; "" for set dressing.
    pub name: String,
    pub mesh: MeshId,
    pub xf: Affine3A,
    pub vis: u8,
    /// Can move after loading. Static objects are merged for speed.
    pub dynamic: bool,
    /// Name of the light whose level scales this object's emission ("" = always on).
    pub glow: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightKind {
    /// Sphere of `radius` metres; `color` is intensity (radiance at 1 m on a facing white-ish wall).
    Point { radius: f32 },
    /// One-sided rectangle spanned by half-axes `u`, `v`, facing `dir`.
    Rect { u: Vec3, v: Vec3 },
    /// Cone facing `dir`; cosines of inner and outer half-angle.
    Spot { radius: f32, cos_in: f32, cos_out: f32 },
    /// Parallel light travelling along `dir` (moon). `color` is irradiance.
    Sun { spread: f32 },
}
#[derive(Clone, Debug)]
pub struct Light {
    pub name: String,
    pub kind: LightKind,
    pub pos: Vec3,
    pub dir: Vec3,
    pub color: Vec3,
    /// Level when nothing overrides it. 0 = off.
    pub level: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Env {
    /// Radiance of rays that leave the building: horizon and zenith.
    pub horizon: Vec3,
    pub zenith: Vec3,
    /// Fog extinction per metre (0.02 dusty room, 0.06 thick).
    pub fog: f32,
    pub fog_tint: Vec3,
    /// Very low constant ambient so blacks keep a hint of shape.
    pub ambient: Vec3,
    /// 0..1 rain streaks (exterior).
    pub rain: f32,
    /// 0..1 floating dust in the beam.
    pub dust: f32,
}
impl Default for Env {
    fn default() -> Self {
        Env { horizon: vec3(0.012, 0.016, 0.022), zenith: vec3(0.004, 0.006, 0.010), fog: 0.018, fog_tint: vec3(0.85, 0.9, 0.88), ambient: vec3(0.0012, 0.0014, 0.0015), rain: 0.0, dust: 0.6 }
    }
}

/// One location. Walkable areas and collision are for the game; the film ignores them.
#[derive(Clone, Default)]
pub struct Set {
    pub meshes: Vec<Mesh>,
    pub objects: Vec<Object>,
    pub lights: Vec<Light>,
    pub env: Env,
    /// Solid boxes (min, max) the player cannot enter.
    pub solids: Vec<(Vec3, Vec3)>,
    /// Named positions with a facing yaw: "spawn", "exit", camera marks. Yaw 0 looks along -Z.
    pub marks: Vec<(String, Vec3, f32)>,
}

impl Set {
    pub fn new(env: Env) -> Self {
        Set { env, ..Default::default() }
    }
    pub fn mesh(&mut self, m: Mesh) -> MeshId {
        self.meshes.push(m);
        self.meshes.len() - 1
    }
    /// Static dressing.
    pub fn put(&mut self, mesh: MeshId, xf: Affine3A) {
        self.objects.push(Object { name: String::new(), mesh, xf, vis: vis::ALL, dynamic: false, glow: String::new() });
    }
    /// Add a mesh used once, static.
    pub fn place(&mut self, m: Mesh, xf: Affine3A) {
        let id = self.mesh(m);
        self.put(id, xf);
    }
    /// Something with a name that can move.
    pub fn actor(&mut self, name: &str, mesh: MeshId, xf: Affine3A) -> &mut Object {
        self.objects.push(Object { name: name.into(), mesh, xf, vis: vis::ALL, dynamic: true, glow: String::new() });
        self.objects.last_mut().unwrap()
    }
    pub fn light(&mut self, name: &str, kind: LightKind, pos: Vec3, dir: Vec3, color: Vec3, level: f32) {
        self.lights.push(Light { name: name.into(), kind, pos, dir: dir.normalize_or(Vec3::NEG_Y), color, level });
    }
    pub fn solid(&mut self, lo: Vec3, hi: Vec3) {
        self.solids.push((lo.min(hi), lo.max(hi)));
    }
    pub fn mark(&mut self, name: &str, p: Vec3, yaw: f32) {
        self.marks.push((name.into(), p, yaw));
    }
    pub fn find_mark(&self, name: &str) -> Option<(Vec3, f32)> {
        self.marks.iter().find(|m| m.0 == name).map(|m| (m.1, m.2))
    }
    pub fn object(&self, name: &str) -> Option<&Object> {
        self.objects.iter().find(|o| o.name == name)
    }
}

/// Physical camera. Looks along local -Z.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub pos: Vec3,
    pub rot: Quat,
    /// Vertical field of view, radians.
    pub fov: f32,
    /// Focus distance and lens radius in metres (0 = pinhole).
    pub focus: f32,
    pub aperture: f32,
}
impl Camera {
    pub fn look(pos: Vec3, target: Vec3, fov_deg: f32) -> Self {
        let f = (target - pos).normalize_or(Vec3::NEG_Z);
        let r = f.cross(Vec3::Y).normalize_or(Vec3::X);
        let rot = Quat::from_mat3(&glam::Mat3::from_cols(r, r.cross(f), -f));
        Camera { pos, rot, fov: fov_deg.to_radians(), focus: pos.distance(target).max(0.3), aperture: 0.0 }
    }
    pub fn fwd(&self) -> Vec3 {
        self.rot * Vec3::NEG_Z
    }
    pub fn lerp(&self, o: &Camera, t: f32) -> Camera {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Camera { pos: self.pos.lerp(o.pos, t), rot: self.rot.slerp(o.rot, t), fov: l(self.fov, o.fov), focus: l(self.focus, o.focus), aperture: l(self.aperture, o.aperture) }
    }
}

/// The explorer's torch.
#[derive(Clone, Copy, Debug)]
pub struct Torch {
    pub pos: Vec3,
    pub dir: Vec3,
    /// 0 = off, 1 = normal.
    pub level: f32,
}
impl Torch {
    pub const COLOR: Vec3 = vec3(20.0, 18.9, 16.6);
    /// Beam profile: hot core, faint ring, wide spill. `c` = cosine from the axis. Peak is 1.
    #[inline]
    pub fn cookie(c: f32) -> f32 {
        if c < 0.5 {
            return 0.0;
        }
        let a = (1.0 - c * c).max(0.0).sqrt() / c; // tan of angle
        let core = (-(a / 0.17) * (a / 0.17)).exp();
        let ring = 0.10 * (-((a - 0.33) / 0.05) * ((a - 0.33) / 0.05)).exp();
        let spill = 0.19 * (1.0 - crate::noise::smoothstep(0.42, 0.95, a));
        (core * 0.81 + ring + spill).min(1.0)
    }
}

/// Everything that varies in time. The film timeline and the game both produce these.
#[derive(Clone, Debug)]
pub struct Frame {
    pub cam: Camera,
    pub torch: Torch,
    /// (object name, new transform)
    pub moves: Vec<(String, Affine3A)>,
    /// (object name, new visibility mask)
    pub shows: Vec<(String, u8)>,
    /// (light name, level)
    pub levels: Vec<(String, f32)>,
    /// Water: (centre, age in seconds, strength).
    pub ripple: Vec<(Vec3, f32, f32)>,
    /// Seconds, for water, dust and rain.
    pub time: f32,
    pub fog_mul: f32,
}
