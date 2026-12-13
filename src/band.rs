//! Notification-area adornment and optional desktop window.
//! A single Shell_NotifyIcon owns the hit target, tray order and accessibility.
//! Only its own reserved rectangle can be covered. Explorer remains unmodified.
use crate::{icon, win::*};
use std::{
    mem::{size_of, zeroed},
    ptr::null,
    sync::{
        atomic::{
            AtomicBool, AtomicIsize, AtomicU32,
            Ordering::{Acquire, Release},
        },
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
mod art;
mod desktop;
pub use desktop::{placement, set_hint};
pub const CHANGED: u32 = 0x80a1;
pub const MANAGE: u32 = 0x80a2;
pub const OFF: u32 = 0x80a3;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub orb: bool,
    pub speed: bool,
    pub snap: bool,
    pub hide_full: bool,
    pub dragon: bool,
    pub pet: bool,
    pub embedded: bool,
    pub size: i32,
    pub opacity: i32,
    pub x: i32,
    pub y: i32,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            orb: false,
            speed: true,
            snap: true,
            hide_full: true,
            dragon: true,
            pet: true,
            embedded: true,
            size: 126,
            opacity: 95,
            x: i32::MIN,
            y: i32::MIN,
        }
    }
}
#[repr(C)]
struct IconId {
    cb: u32,
    owner: H,
    id: u32,
    guid: [u8; 16],
}
#[repr(C)]
struct Contrast {
    cb: u32,
    flags: u32,
    name: H,
}
#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconGetRect(id: *const IconId, r: *mut Rect) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
}
#[link(name = "user32")]
extern "system" {
    fn GetClientRect(h: H, r: *mut Rect) -> i32;
    fn GetWindowRect(h: H, r: *mut Rect) -> i32;
    fn GetParent(h: H) -> H;
    fn GetShellWindow() -> H;
    fn FindWindowExW(parent: H, after: H, class: *const u16, name: *const u16) -> H;
    fn ScreenToClient(h: H, p: *mut Pt) -> i32;
    fn GetWindowDpiAwarenessContext(h: H) -> H;
    fn SetThreadDpiAwarenessContext(h: H) -> H;
    fn IsWindowVisible(h: H) -> i32;
    fn DestroyWindow(h: H) -> i32;
    fn UpdateLayeredWindow(
        h: H,
        dc: H,
        at: *const Pt,
        extent: *const Pt,
        src: H,
        origin: *const Pt,
        key: u32,
        blend: *const [u8; 4],
        flags: u32,
    ) -> i32;
    fn SystemParametersInfoW(action: u32, val: u32, buf: *mut u8, flags: u32) -> i32;
    fn PostThreadMessageW(t: u32, id: u32, w: usize, l: isize) -> i32;
    fn PeekMessageW(m: *mut Msg, w: H, min: u32, max: u32, flags: u32) -> i32;
}
fn animation() -> bool {
    unsafe {
        let mut enable = 1i32;
        let mut contrast = Contrast {
            cb: size_of::<Contrast>() as u32,
            flags: 0,
            name: 0,
        };
        SystemParametersInfoW(0x1042, 0, &mut enable as *mut _ as _, 0);
        SystemParametersInfoW(0x42, contrast.cb, &mut contrast as *mut _ as _, 0);
        enable != 0 && contrast.flags & 1 == 0
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Pose {
    load: u32,
    mode: u32,
    t: u32,
}
impl Pose {
    fn new(load: u32, mode: u32, t: u32) -> Self {
        Self {
            load: load.min(100),
            mode,
            t: if mode > 0 { t % 12 } else { 0 },
        }
    }
    fn phase(self) -> f32 {
        self.t as f32 / 12.
    }
    fn lift(self) -> f32 {
        let phase = self.phase() * std::f32::consts::TAU;
        match self.mode {
            1 => (phase.min(std::f32::consts::PI)).sin() * 0.78 + (phase * 0.5).sin() * 0.24,
            2 => 0.45 - 0.55 * (phase * 2.).cos(),
            3 => phase.sin().abs() * if self.t < 6 { 1. } else { 0.55 },
            _ => 0.,
        }
    }
}
fn register(
    name: &str,
    style: u32,
    proc: unsafe extern "system" fn(H, u32, usize, isize) -> isize,
) {
    unsafe {
        let klass = wide(name);
        let wc = Class {
            style,
            proc,
            cls: 0,
            extra: 0,
            module: GetModuleHandleW(null()),
            icon: 0,
            cursor: LoadCursorW(0, 32649 as _),
            bg: 0,
            menu: null(),
            name: klass.as_ptr(),
        };
        RegisterClassW(&wc);
    }
}
struct Dib {
    dc: H,
    bitmap: H,
    old: H,
    bits: *mut u32,
    w: i32,
    h: i32,
}
impl Dib {
    fn new(w: i32, h: i32) -> Option<Self> {
        if !(1..=2048).contains(&w) || !(1..=2048).contains(&h) {
            return None;
        }
        unsafe {
            let mut dib = Self {
                dc: CreateCompatibleDC(0),
                bitmap: 0,
                old: 0,
                bits: std::ptr::null_mut(),
                w,
                h,
            };
            if dib.dc == 0 {
                return None;
            }
            dib.bitmap = CreateDIBSection(
                dib.dc,
                &icon::DibHeader::panel(w, h),
                0,
                &mut dib.bits,
                0,
                0,
            );
            if dib.bitmap == 0 || dib.bits.is_null() {
                return None;
            }
            dib.old = SelectObject(dib.dc, dib.bitmap);
            if dib.old == 0 || dib.old == -1 {
                return None;
            }
            Some(dib)
        }
    }
    fn px(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }
    fn show(&self, win: H, pos: Option<Pt>, alpha: u8) -> bool {
        let size = Pt {
            x: self.w,
            y: self.h,
        };
        unsafe {
            UpdateLayeredWindow(
                win,
                0,
                pos.as_ref().map_or(null(), |p| p as *const Pt),
                &size,
                self.dc,
                &Pt::default(),
                0,
                &[0, 0, alpha, 1],
                2,
            ) != 0
        }
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            if self.old != 0 && self.old != -1 {
                SelectObject(self.dc, self.old);
            }
            if self.bitmap != 0 {
                DeleteObject(self.bitmap);
            }
            if self.dc != 0 {
                DeleteDC(self.dc);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slot {
    host: H,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl Slot {
    fn fits(self, client: Rect, sm: i32) -> bool {
        (16..=96).contains(&sm)
            && (sm * 3 / 2..=sm * 2).contains(&self.w)
            && (sm * 9 / 4..=sm * 4).contains(&self.h)
            && self.x >= client.l
            && self.y >= client.t
            && self.x + self.w <= client.r
            && self.y + self.h <= client.b
    }
    fn locate(owner: H, sm: i32) -> Option<Self> {
        unsafe {
            let mut zone = Rect::default();
            let id = IconId {
                cb: size_of::<IconId>() as u32,
                owner,
                id: 1,
                guid: [0; 16],
            };
            if Shell_NotifyIconGetRect(&id, &mut zone) != 0 {
                return None;
            }
            let mut r = Rect::default();
            let bar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
            if bar == 0
                || GetWindowRect(bar, &mut r) == 0
                || zone.l < r.l
                || zone.t < r.t
                || zone.r > r.r
                || zone.b > r.b
            {
                return None;
            }
            let mut host = bar;
            for class in ["TrayNotifyWnd", "SysPager", "ToolbarWindow32"] {
                host = FindWindowExW(host, 0, wide(class).as_ptr(), null());
                if host == 0 {
                    return None;
                }
            }
            let mut origin = Pt {
                x: zone.l,
                y: zone.t,
            };
            let pid = owner_pid(host);
            if pid == 0
                || pid != owner_pid(bar)
                || pid != owner_pid(GetShellWindow())
                || IsWindowVisible(host) == 0
                || ScreenToClient(host, &mut origin) == 0
                || GetClientRect(host, &mut r) == 0
            {
                return None;
            }
            let item = Self {
                host,
                x: origin.x,
                y: origin.y,
                w: zone.r - zone.l,
                h: zone.b - zone.t,
            };
            item.fits(r, sm).then_some(item)
        }
    }
}
fn owner_pid(h: H) -> u32 {
    let mut pid = 0;
    if h != 0 {
        unsafe {
            GetWindowThreadProcessId(h, &mut pid);
        }
    }
    pid
}
const EMBED: &str = "Qingzhou.Rust.Band";
unsafe extern "system" fn child_proc(h: H, msg: u32, wp: usize, lp: isize) -> isize {
    if msg == 0x84 {
        return -1;
    }
    DefWindowProcW(h, msg, wp, lp)
}
#[derive(Default)]
struct Layer {
    h: H,
    slot: Option<Slot>,
}
impl Layer {
    fn remove(&mut self) {
        if owner_pid(self.h) == std::process::id() {
            unsafe {
                DestroyWindow(self.h);
            }
        }
        self.h = 0;
        self.slot = None;
    }
    fn paint(&mut self, s: Slot, data: &[u32]) -> bool {
        unsafe {
            let mut client = Rect::default();
            if data.len() != (s.w * s.h) as usize
                || GetClientRect(s.host, &mut client) == 0
                || s.x < 0
                || s.y < 0
                || s.x + s.w > client.r
                || s.y + s.h > client.b
            {
                return false;
            }
            if self.h != 0
                && (GetParent(self.h) != s.host || owner_pid(self.h) != std::process::id())
            {
                self.remove();
            }
            if self.h == 0 {
                let dpi = GetWindowDpiAwarenessContext(s.host);
                if dpi != 0 {
                    SetThreadDpiAwarenessContext(dpi);
                }
                self.h = CreateWindowExW(
                    0x08080024,
                    wide(EMBED).as_ptr(),
                    wide("Qingzhou.TaskbarBand").as_ptr(),
                    0x4c000000,
                    s.x,
                    s.y,
                    s.w,
                    s.h,
                    s.host,
                    0,
                    GetModuleHandleW(null()),
                    null(),
                );
            }
            if self.h == 0 || GetParent(self.h) != s.host {
                return false;
            }
            let Some(mut dib) = Dib::new(s.w, s.h) else {
                return false;
            };
            dib.px().copy_from_slice(data);
            if !dib.show(self.h, None, 255) {
                return false;
            }
            if self.slot != Some(s) && SetWindowPos(self.h, 0, s.x, s.y, s.w, s.h, 0x54) == 0 {
                return false;
            }
            self.slot = Some(s);
            true
        }
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        self.remove();
    }
}

// A child of the toolbar can share the shell input queue. Its worker never
// scans processes, reads files or waits for the main app to finish a call.
struct Frame(Slot, Vec<u32>);
#[derive(Default)]
struct Worker {
    tid: AtomicU32,
    live: AtomicIsize,
    stop: AtomicBool,
    pending: Mutex<Option<Option<Frame>>>,
}
impl Worker {
    fn launch(owner: H) -> Option<Arc<Self>> {
        let shared = Arc::new(Self::default());
        let q = shared.clone();
        std::thread::Builder::new()
            .name("dragon-band".into())
            .spawn(move || unsafe {
                register(EMBED, 0, child_proc);
                let mut msg: Msg = zeroed();
                PeekMessageW(&mut msg, 0, 0, 0, 0);
                q.tid.store(GetCurrentThreadId(), Release);
                let mut layer = Layer::default();
                while !q.stop.load(Acquire) {
                    let work = q.pending.lock().ok().and_then(|mut p| p.take());
                    if let Some(update) = work {
                        let old = q.live.load(Acquire);
                        if !update.is_some_and(|Frame(s, px)| layer.paint(s, &px)) {
                            layer.remove();
                        }
                        q.live.store(layer.h, Release);
                        if old != layer.h {
                            PostMessageW(owner, 0x113, 83, 0);
                        }
                    }
                    if GetMessageW(&mut msg, 0, 0, 0) <= 0 {
                        break;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                q.live.store(0, Release);
                q.tid.store(0, Release);
            })
            .ok()?;
        Some(shared)
    }
    fn poke(&self) {
        let tid = self.tid.load(Acquire);
        if tid != 0 {
            unsafe {
                PostThreadMessageW(tid, 0x8066, 0, 0);
            }
        }
    }
    fn update(&self, value: Option<Frame>) {
        if let Ok(mut p) = self.pending.lock() {
            *p = Some(value);
        }
        self.poke();
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TrayKey(i32, Pose, bool, bool);
pub struct Band {
    owner: H,
    icon: H,
    key: Option<TrayKey>,
    worker: Option<Arc<Worker>>,
    last: Option<(Slot, Pose, bool)>,
    desktop: desktop::Desktop,
    can_animate: bool,
    settings_check: Option<Instant>,
}
impl Band {
    pub fn new(owner: H) -> Self {
        Self {
            owner,
            icon: 0,
            key: None,
            worker: None,
            last: None,
            desktop: desktop::Desktop::default(),
            can_animate: true,
            settings_check: None,
        }
    }
    #[allow(dead_code)]
    pub fn covered(&self) -> bool {
        self.key.is_some_and(|k| k.3)
    }
    fn shell(&mut self, add: bool, size: i32, pose: Pose, pet: bool, covered: bool) {
        let key = TrayKey(
            size,
            if covered {
                Pose::new(pose.load, 0, 0)
            } else {
                pose
            },
            pet,
            covered,
        );
        if !add && self.key == Some(key) {
            return;
        }
        let image = if covered {
            icon::transparent(size)
        } else if pet {
            icon::create(size, pose.load as _, pose.mode, pose.t)
        } else {
            icon::from_bgra(size, &art::sprite(size, size, false, pose))
        };
        if image == 0 {
            return;
        }
        let ok = notify(
            self.owner,
            if add || self.icon == 0 { 0 } else { 1 },
            image,
            pose.load,
        ) || notify(
            self.owner,
            if add || self.icon == 0 { 1 } else { 0 },
            image,
            pose.load,
        );
        unsafe {
            if ok {
                if self.icon != 0 {
                    DestroyIcon(self.icon);
                }
                self.icon = image;
                self.key = Some(key);
            } else {
                DestroyIcon(image);
                self.key = None;
            }
        }
    }
    pub fn update(
        &mut self,
        add: bool,
        load: u32,
        mode: u32,
        t: u32,
        opts: Options,
        down: &str,
        up: &str,
    ) {
        if self
            .settings_check
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(3))
        {
            self.can_animate = animation();
            self.settings_check = Some(Instant::now());
        }
        let pose = Pose::new(load, if self.can_animate { mode } else { 0 }, t);
        let sm = unsafe { GetSystemMetrics(49) }.clamp(16, 96);
        if add || self.icon == 0 {
            self.shell(true, sm, pose, opts.pet, false);
        }
        let slot = if opts.embedded {
            Slot::locate(self.owner, sm)
        } else {
            None
        };
        let mut covered = false;
        if let Some(s) = slot {
            if self.worker.is_none() {
                self.worker = Worker::launch(self.owner);
            }
            if let Some(worker) = self.worker.as_ref() {
                let h = worker.live.load(Acquire);
                covered = h != 0
                    && unsafe { GetParent(h) == s.host && IsWindowVisible(h) != 0 }
                    && owner_pid(h) == std::process::id();
                if !covered || self.last != Some((s, pose, opts.pet)) {
                    worker.update(Some(Frame(s, art::sprite(s.w, s.h, opts.pet, pose))));
                    self.last = Some((s, pose, opts.pet));
                }
            }
        } else if self.last.take().is_some() {
            if let Some(worker) = &self.worker {
                worker.update(None);
            }
        }
        self.shell(false, sm, pose, opts.pet, covered);
        self.desktop
            .update(self.owner, opts, pose, self.can_animate, down, up);
    }
}
impl Drop for Band {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.stop.store(true, Release);
            worker.poke();
        }
        if self.icon != 0 {
            notify(self.owner, 2, 0, 0);
            unsafe {
                DestroyIcon(self.icon);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clip_to_reservation() {
        let area = Rect {
            l: 0,
            t: 0,
            r: 192,
            b: 40,
        };
        let item = Slot {
            host: 0,
            x: 168,
            y: 0,
            w: 24,
            h: 40,
        };
        assert!(item.fits(area, 16));
        for s in [
            Slot { x: 169, ..item },
            Slot { w: 18, ..item },
            Slot { h: 24, ..item },
            Slot { x: -1, ..item },
            Slot { y: -1, ..item },
        ] {
            assert!(!s.fits(area, 16))
        }
        assert_eq!(size_of::<IconId>(), 40);
    }
    #[test]
    fn sprite_and_alpha() {
        for (w, h) in [(16, 16), (24, 40), (30, 50), (36, 60), (48, 80)] {
            let mut keys = std::collections::HashSet::new();
            for level in 0..=100 {
                let pet = h != w;
                let data = art::sprite(w, h, pet, Pose::new(level, 0, 0));
                assert_eq!(data.len(), (w * h) as usize);
                let white: Vec<bool> = data.iter().map(|pixel| *pixel == 0xffffffff).collect();
                assert!(keys.insert(white), "{}% at {} px", level, w);
                assert!(data
                    .iter()
                    .all(|&px| [0, 8, 16].iter().all(|k| (px >> k) & 255 <= px >> 24)));
            }
            for mode in 1..=3 {
                let (a, b) = (
                    art::sprite(w, h, h != w, Pose::new(58, mode, 0)),
                    art::sprite(w, h, h != w, Pose::new(58, mode, 4)),
                );
                assert_ne!(a, b);
            }
            let placeholder = icon::transparent(w);
            assert_ne!(placeholder, 0);
            unsafe {
                assert_ne!(DestroyIcon(placeholder), 0);
            }
        }
    }
    #[test]
    fn hidden_parent_only() {
        // No Explorer windows or notification icons are used by this check.
        unsafe {
            register(EMBED, 0, child_proc);
            let parent = CreateWindowExW(
                0,
                wide(EMBED).as_ptr(),
                null(),
                0x80000000,
                -4096,
                -4096,
                192,
                40,
                0,
                0,
                GetModuleHandleW(null()),
                null(),
            );
            assert_ne!(parent, 0);
            let mut bounds = Rect::default();
            assert_ne!(GetWindowRect(parent, &mut bounds), 0);
            let mut layer = Layer::default();
            for x in [168, 0, 96] {
                let slot = Slot {
                    host: parent,
                    x,
                    y: 0,
                    w: 24,
                    h: 40,
                };
                for mode in 0..=3 {
                    let pixels = art::sprite(slot.w, slot.h, x != 0, Pose::new(67, mode, 4));
                    let prev = layer.h;
                    assert!(
                        layer.paint(slot, &pixels),
                        "layer failed: {}",
                        GetLastError()
                    );
                    if prev != 0 {
                        assert_eq!(prev, layer.h);
                    }
                    assert_eq!(GetParent(layer.h), parent);
                    assert_eq!(IsWindowVisible(layer.h), 0);
                    let mut child = Rect::default();
                    assert_ne!(GetWindowRect(layer.h, &mut child), 0);
                    assert_eq!(
                        (
                            child.l - bounds.l,
                            child.t - bounds.t,
                            child.r - child.l,
                            child.b - child.t
                        ),
                        (x, 0, 24, 40)
                    );
                }
            }
            assert_ne!(DestroyWindow(parent), 0);
            assert_eq!(owner_pid(layer.h), 0);
        }
    }
}
