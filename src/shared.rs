//! Cross-thread toolbox state. All mutations return to the owner window.
use crate::{
    band::Options,
    metrics::Reading,
    prefs::Prefs,
    win::{Memory, PostMessageW, H},
};
use std::sync::{
    atomic::{AtomicIsize, Ordering::*},
    Mutex,
};
pub const APPLY: u32 = 0x83b1;
pub const LOGIN: u32 = 0x83b2;
pub const QUIT: u32 = 0x83b3;
pub const BOOST: u32 = 0x83b4;
type Snapshot = (Prefs, Reading, u32, Memory);
static MAIN: AtomicIsize = AtomicIsize::new(0);
static STATE: Mutex<Option<Snapshot>> = Mutex::new(None);
static PENDING: Mutex<Option<Options>> = Mutex::new(None);
pub fn publish(hwnd: H, p: &Prefs, r: &Reading, cpu: u32, mem: Memory) {
    MAIN.store(hwnd, Release);
    if let Ok(mut s) = STATE.lock() {
        *s = Some((p.clone(), r.clone(), cpu, mem))
    }
}
pub fn get() -> Snapshot {
    STATE
        .lock()
        .ok()
        .and_then(|s| s.clone())
        .unwrap_or_default()
}
fn post(m: u32) {
    let w = MAIN.load(Acquire);
    if w != 0 {
        unsafe {
            PostMessageW(w, m, 0, 0);
        }
    }
}
pub fn update(opt: Options) {
    if let Ok(mut s) = STATE.lock() {
        if let Some(s) = s.as_mut() {
            s.0.opt = opt;
        }
    }
    if let Ok(mut q) = PENDING.lock() {
        *q = Some(opt)
    }
    post(APPLY)
}
pub fn pull() -> Option<Options> {
    PENDING.lock().ok()?.take()
}
pub fn startup() {
    post(LOGIN)
}
pub fn quit() {
    post(QUIT)
}
pub fn boost() {
    post(BOOST)
}
