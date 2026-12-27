//! The packed files next to the program or the page.
#[cfg(not(target_arch = "wasm32"))]
mod on {
    use std::path::PathBuf;
    /// `WARD_DATA`, or `data` beside the program. `None` when the game has to build everything itself.
    pub fn dir() -> Option<PathBuf> {
        let d = match std::env::var_os("WARD_DATA") {
            Some(d) => PathBuf::from(d),
            None => std::env::current_exe().ok()?.parent()?.join("data"),
        };
        d.is_dir().then_some(d)
    }
    pub fn ask(_: &str) {}
    /// The file at once, or `None` if there is no such file.
    pub fn take(name: &str) -> Option<Result<Vec<u8>, String>> {
        std::fs::read(dir()?.join(name)).ok().map(Ok)
    }
}
#[cfg(target_arch = "wasm32")]
mod on {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::{JsFuture, spawn_local};
    type State = Option<Result<Vec<u8>, String>>;
    thread_local!(static GOT: RefCell<HashMap<String, State>> = RefCell::default());

    async fn get(name: &str) -> Result<Vec<u8>, JsValue> {
        let w = web_sys::window().ok_or("no window")?;
        let r: web_sys::Response = JsFuture::from(w.fetch_with_str(&format!("data/{name}"))).await?.dyn_into()?;
        if !r.ok() {
            return Err(format!("the server said {}", r.status()).into());
        }
        Ok(js_sys::Uint8Array::new(&JsFuture::from(r.array_buffer()?).await?).to_vec())
    }
    pub async fn sleep(ms: i32) {
        let p = js_sys::Promise::new(&mut |go, _| {
            if let Some(w) = web_sys::window() {
                let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&go, ms);
            }
        });
        let _ = JsFuture::from(p).await;
    }
    /// Start fetching, unless it is already under way.
    pub fn ask(name: &str) {
        if GOT.with_borrow_mut(|g| g.contains_key(name) || g.insert(name.into(), None).is_some()) {
            return;
        }
        let name = name.to_string();
        spawn_local(async move {
            // connections drop and come back
            let mut r = get(&name).await;
            for k in 1..8 {
                if r.is_ok() {
                    break;
                }
                sleep(400 * k * k).await;
                r = get(&name).await;
            }
            let r = r.map_err(|e| format!("{name}: {e:?}"));
            if let Err(e) = &r {
                crate::web_state(&format!("Could not fetch {e}"));
            }
            GOT.with_borrow_mut(|g| g.insert(name, Some(r)));
        });
    }
    /// The file if it has arrived; asks for it if nobody did.
    pub fn take(name: &str) -> State {
        ask(name);
        GOT.with_borrow_mut(|g| if g.get(name).is_some_and(|s| s.is_some()) { g.remove(name).flatten() } else { None })
    }
}
pub use on::*;
