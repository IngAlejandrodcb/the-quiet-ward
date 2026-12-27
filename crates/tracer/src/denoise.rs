//! Intel Open Image Denoise through its C interface, loaded at run time. Without the library the
//! image is returned as it is.
use crate::render::Buffers;
use glam::Vec3;
use libloading::{Library, Symbol};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::PathBuf;

type P = *mut c_void;
pub struct Denoiser {
    lib: Library,
    dev: P,
    filter: P,
    size: (usize, usize),
}
unsafe impl Send for Denoiser {}

impl Denoiser {
    pub fn new() -> Option<Denoiser> {
        let dir = std::env::var_os("OIDN_LIB").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../vendor/lib")));
        // SAFETY: calls follow the documented OIDN 2 C API.
        unsafe {
            let lib = Library::new(dir.join("libOpenImageDenoise.so.2")).map_err(|e| eprintln!("no denoiser: {e}")).ok()?;
            let new: Symbol<unsafe extern "C" fn(c_int) -> P> = lib.get(b"oidnNewDevice").ok()?;
            let commit: Symbol<unsafe extern "C" fn(P)> = lib.get(b"oidnCommitDevice").ok()?;
            let int: Symbol<unsafe extern "C" fn(P, *const c_char, c_int)> = lib.get(b"oidnSetDeviceInt").ok()?;
            let flag: Symbol<unsafe extern "C" fn(P, *const c_char, bool)> = lib.get(b"oidnSetDeviceBool").ok()?;
            let dev = new(1); // CPU
            // as many threads as the renderer, free to move: the machine may be shared
            int(dev, c"numThreads".as_ptr(), rayon::current_num_threads() as c_int);
            flag(dev, c"setAffinity".as_ptr(), false);
            commit(dev);
            let d = Denoiser { lib, dev, filter: std::ptr::null_mut(), size: (0, 0) };
            d.check()?;
            Some(d)
        }
    }
    fn check(&self) -> Option<()> {
        unsafe {
            let f: Symbol<unsafe extern "C" fn(P, *mut *const c_char) -> c_int> = self.lib.get(b"oidnGetDeviceError").ok()?;
            let mut m = std::ptr::null();
            if f(self.dev, &mut m) != 0 {
                eprintln!("denoiser: {}", CStr::from_ptr(m).to_string_lossy());
                return None;
            }
        }
        Some(())
    }
    /// Denoise `b.color` in place and give back the noisy original.
    pub fn run(&mut self, b: &mut Buffers) -> Option<Vec<Vec3>> {
        let out = vec![Vec3::ZERO; b.w * b.h];
        unsafe {
            let new: Symbol<unsafe extern "C" fn(P, *const c_char) -> P> = self.lib.get(b"oidnNewFilter").ok()?;
            let img: Symbol<unsafe extern "C" fn(P, *const c_char, P, c_int, usize, usize, usize, usize, usize)> = self.lib.get(b"oidnSetSharedFilterImage").ok()?;
            let flag: Symbol<unsafe extern "C" fn(P, *const c_char, bool)> = self.lib.get(b"oidnSetFilterBool").ok()?;
            let int: Symbol<unsafe extern "C" fn(P, *const c_char, c_int)> = self.lib.get(b"oidnSetFilterInt").ok()?;
            let commit: Symbol<unsafe extern "C" fn(P)> = self.lib.get(b"oidnCommitFilter").ok()?;
            let exec: Symbol<unsafe extern "C" fn(P)> = self.lib.get(b"oidnExecuteFilter").ok()?;
            if self.filter.is_null() {
                self.filter = new(self.dev, c"RT".as_ptr());
            }
            self.size = (b.w, b.h);
            for (n, v) in [(c"color", &b.color), (c"albedo", &b.albedo), (c"normal", &b.normal), (c"output", &out)] {
                img(self.filter, n.as_ptr(), v.as_ptr() as P, 3, b.w, b.h, 0, 0, 0);
            }
            flag(self.filter, c"hdr".as_ptr(), true);
            int(self.filter, c"quality".as_ptr(), 6); // high
            commit(self.filter);
            exec(self.filter);
        }
        self.check()?;
        Some(std::mem::replace(&mut b.color, out))
    }
}
