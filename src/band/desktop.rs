//! Draggable, borderless, per-pixel-alpha desktop orb. All coordinates persisted
//! in options.ini stay in the same 96 dpi units that the previous WPF app used.
use super::art::{over, Canvas};
use super::*;
use std::cell::RefCell;
const CLASS_ORB: &str = "Qingzhou.Rust.Desktop";
#[repr(C)]
struct Track {
    size: u32,
    flags: u32,
    window: H,
    delay: u32,
}
#[link(name = "user32")]
extern "system" {
    fn SetCapture(w: H) -> H;
    fn ReleaseCapture() -> i32;
    fn GetDoubleClickTime() -> u32;
    fn TrackMouseEvent(track: *mut Track) -> i32;
    fn MonitorFromWindow(w: H, flags: u32) -> H;
}
fn dpi() -> i32 {
    (unsafe { GetDpiForSystem() } as i32).clamp(96, 384)
}
fn scaled(x: i32, scale: i32) -> i32 {
    ((x as f64) * scale as f64 / 96.).round() as i32
}
fn logical(x: i32, scale: i32) -> i32 {
    (x as f64 * 96. / scale as f64).round() as i32
}
fn monitor(p: Pt) -> Monitor {
    unsafe {
        let mut info: Monitor = zeroed();
        info.cb = size_of::<Monitor>() as u32;
        GetMonitorInfoW(MonitorFromPoint(p, 2), &mut info);
        info
    }
}
fn fullscreen(p: Pt) -> bool {
    unsafe {
        let active = GetForegroundWindow();
        if active == 0
            || active == GetShellWindow()
            || owner_pid(active) == std::process::id()
            || MonitorFromWindow(active, 2) != MonitorFromPoint(p, 2)
        {
            return false;
        }
        let mut name = [0u16; 96];
        let len = GetClassNameW(active, name.as_mut_ptr(), 96).max(0) as usize;
        if matches!(
            String::from_utf16_lossy(&name[..len]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }
        let mut r = Rect::default();
        let f = monitor(p).full;
        GetWindowRect(active, &mut r) != 0 && r.l <= f.l && r.t <= f.t && r.r >= f.r && r.b >= f.b
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Bounds {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    right: bool,
}
impl Bounds {
    fn middle(self) -> Pt {
        Pt {
            x: self.x + self.w / 2,
            y: self.y + self.h / 2,
        }
    }
}
fn bounds(c: Options, scale: i32) -> Bounds {
    let sq = c.size.clamp(84, 204);
    let w = scaled(
        if c.dragon {
            sq
        } else if c.speed {
            184
        } else {
            82
        },
        scale,
    );
    let h = scaled(if c.dragon { sq } else { 82 }, scale);
    let placed = c.x != i32::MIN && c.y != i32::MIN;
    let x = scaled(c.x.clamp(-1_000_000, 1_000_000), scale);
    let y = scaled(c.y.clamp(-1_000_000, 1_000_000), scale);
    let m = monitor(if placed {
        Pt {
            x: x + w / 2,
            y: y + h / 2,
        }
    } else {
        Pt::default()
    })
    .area;
    let edge = scaled(3, scale);
    let l = m.l + edge;
    let r = (m.r - w - edge).max(l);
    let t = m.t + edge;
    let b = (m.b - h - edge).max(t);
    let mut x = if placed {
        x
    } else {
        r - scaled(if c.dragon { 38 } else { 12 }, scale)
    }
    .clamp(l, r);
    let mut y = if placed {
        y
    } else if c.dragon {
        b
    } else {
        t + (b - t) * 63 / 100
    }
    .clamp(t, b);
    if c.snap {
        if x - l < scaled(30, scale) {
            x = l
        } else if r - x < scaled(30, scale) {
            x = r
        }
        if b - y < scaled(25, scale) {
            y = b
        } else if y - t < scaled(25, scale) {
            y = t
        }
    }
    Bounds {
        x,
        y,
        w,
        h,
        right: x >= (l + r) / 2,
    }
}
#[derive(Default)]
struct Mouse {
    owner: H,
    opts: Options,
    b: Bounds,
    start: Option<(Pt, Pt)>,
    dragging: bool,
    entered: Option<Instant>,
    waiting: bool,
}
thread_local! {
    static INPUT:RefCell<Mouse>=RefCell::new(Mouse::default());
    static HINT:RefCell<String>=const{RefCell::new(String::new())};
}
pub fn set_hint(text: &str) {
    HINT.with(|h| h.replace(text.chars().take(136).collect()));
}
pub fn placement() -> (i32, i32, i32) {
    INPUT.with(|i| {
        let m = i.borrow();
        (m.opts.x, m.opts.y, m.opts.size)
    })
}
impl Mouse {
    fn save(&mut self) {
        let scale = dpi();
        self.b = bounds(self.opts, scale);
        self.opts.x = logical(self.b.x, scale);
        self.opts.y = logical(self.b.y, scale);
        self.post(CHANGED, 0);
    }
    fn post(&self, msg: u32, lp: isize) {
        unsafe {
            PostMessageW(self.owner, msg, 0, lp);
        }
    }
    fn cancel(&mut self, h: H) {
        self.waiting = false;
        unsafe {
            KillTimer(h, 1);
        }
    }
}
unsafe extern "system" fn orb_proc(h: H, msg: u32, w: usize, l: isize) -> isize {
    INPUT.with(|cell| {
        let Ok(mut m) = cell.try_borrow_mut() else {
            return DefWindowProcW(h, msg, w, l);
        };
        let p = cursor();
        match msg {
            0x21 => return 3, // MA_NOACTIVATE
            0x201 | 0x203 => {
                let twice = msg == 0x203 && m.waiting;
                m.cancel(h);
                if twice {
                    m.start = None;
                    m.post(TRAY, 0x203);
                } else {
                    m.start = Some((p, Pt { x: m.b.x, y: m.b.y }));
                    m.dragging = false;
                    SetCapture(h);
                }
            }
            0x200 => {
                if let Some((at, origin)) = m.start {
                    let dx = p.x - at.x;
                    let dy = p.y - at.y;
                    if m.dragging || dx.abs() + dy.abs() >= scaled(5, dpi()) {
                        m.dragging = true;
                        SetWindowPos(h, 0, origin.x + dx, origin.y + dy, 0, 0, 0x15);
                    }
                } else if m.entered.is_none() {
                    m.entered = Some(Instant::now());
                    TrackMouseEvent(&mut Track {
                        size: size_of::<Track>() as u32,
                        flags: 2,
                        window: h,
                        delay: 0,
                    });
                    SetTimer(h, 2, 85, 0);
                }
            }
            0x2a3 => {
                m.entered = None;
                KillTimer(h, 2);
                PostMessageW(m.owner, 0x113, 83, 0);
            }
            0x202 => {
                if let Some((at, origin)) = m.start.take() {
                    ReleaseCapture();
                    if m.dragging {
                        m.opts.x = logical(origin.x + p.x - at.x, dpi());
                        m.opts.y = logical(origin.y + p.y - at.y, dpi());
                        m.dragging = false;
                        m.save();
                        SetWindowPos(h, 0, m.b.x, m.b.y, 0, 0, 0x15);
                    } else {
                        m.waiting = SetTimer(h, 1, GetDoubleClickTime() + 35, 0) != 0;
                    }
                }
            }
            0x215 => {
                m.start = None;
                m.dragging = false;
            }
            0x20a if m.opts.dragon && m.start.is_none() => {
                let dz = ((w >> 16) as i16).signum() as i32;
                let old = m.opts.size;
                m.opts.size = (old + 6 * dz).clamp(84, 204);
                if old != m.opts.size {
                    let a = monitor(m.b.middle()).area;
                    let center = m.b.middle();
                    m.opts.x = logical(m.b.x, dpi());
                    m.opts.y = logical(m.b.y, dpi());
                    if center.x > (a.l + a.r) / 2 {
                        m.opts.x += old - m.opts.size;
                    }
                    if center.y > (a.t + a.b) / 2 {
                        m.opts.y += old - m.opts.size;
                    }
                    m.save();
                }
            }
            0x204 => m.cancel(h),
            0x205 => {
                m.cancel(h);
                m.post(TRAY, 0x205);
            }
            0x113 if w == 1 => {
                KillTimer(h, 1);
                if m.waiting {
                    m.waiting = false;
                    m.post(MANAGE, 0);
                }
            }
            0x113 if w == 2 => {
                if m.entered
                    .is_none_or(|at| at.elapsed() >= Duration::from_millis(1120))
                {
                    KillTimer(h, 2);
                }
                PostMessageW(m.owner, 0x113, 83, 0);
            }
            0x10 => {
                m.cancel(h);
                m.post(OFF, 0);
            }
            _ => return DefWindowProcW(h, msg, w, l),
        }
        0
    })
}
fn text(target: &mut Canvas, r: Rect, label: &str, font: i32, color: u32, center: bool) {
    let w = r.r - r.l;
    let h = r.b - r.t;
    let Some(mut dib) = Dib::new(w, h) else {
        return;
    };
    dib.px().fill(0);
    unsafe {
        let face = CreateFontW(
            -font,
            0,
            0,
            0,
            650,
            0,
            0,
            0,
            1,
            0,
            0,
            4,
            0,
            wide("Microsoft YaHei UI").as_ptr(),
        );
        if face == 0 {
            return;
        }
        let old = SelectObject(dib.dc, face);
        SetTextColor(dib.dc, 0xffffff);
        SetBkMode(dib.dc, 1);
        let mut local = Rect {
            l: 0,
            t: 0,
            r: w,
            b: h,
        };
        DrawTextW(
            dib.dc,
            wide(label).as_ptr(),
            -1,
            &mut local,
            0x824 | u32::from(center),
        );
        GdiFlush();
        SelectObject(dib.dc, old);
        DeleteObject(face);
    }
    let mask = dib.px();
    for y in 0..h {
        for x in 0..w {
            let a = mask[(y * w + x) as usize] & 255;
            if a > 0 && x + r.l >= 0 && y + r.t >= 0 && x + r.l < target.w && y + r.t < target.h {
                let idx = ((y + r.t) * target.w + x + r.l) as usize;
                target.px[idx] = over(target.px[idx], color, a);
            }
        }
    }
}
fn dragon_art(d: i32) -> Vec<u32> {
    let Some(mut dib) = Dib::new(d, d) else {
        return vec![];
    };
    dib.px().fill(0);
    unsafe {
        let art = LoadImageW(GetModuleHandleW(null()), 1 as *const u16, 1, 128, 128, 0);
        if art == 0 {
            return vec![];
        }
        DrawIconEx(dib.dc, 0, 0, art, d, d, 0, 0, 3);
        GdiFlush();
        DestroyIcon(art);
    }
    dib.px().to_vec()
}
fn dragon(c: &mut Canvas, art: &[u32], p: Pose) {
    let d = c.w;
    let lift = (p.lift() * d as f32 * 0.026).round() as i32;
    let sway = (p.phase() * std::f32::consts::TAU).sin() * d as f32 * 0.024;
    if art.len() == c.px.len() {
        if p.mode == 0 {
            c.px.copy_from_slice(art);
        } else {
            for y in 0..d {
                let shift = (sway * (0.75 - y as f32 / d as f32)).round() as i32;
                for x in 0..d {
                    c.point(x + shift, y - lift, art[(y * d + x) as usize]);
                }
            }
        }
    }
    let x = (d * 492 / 1000).max(1);
    let y = d * 752 / 1000 - lift;
    let n = d * 43 / 100;
    c.meter(x - n / 2, y - n / 2, n, p);
    text(
        c,
        Rect {
            l: x - n / 2,
            t: y - n / 2,
            r: x + n / 2,
            b: y + n / 2,
        },
        &format!("{}%", p.load),
        n * if p.load == 100 { 28 } else { 34 } / 100,
        0xffffff,
        true,
    );
    c.glint(x + n / 5, y - n / 4, n / 24);
    if p.mode > 0 && p.t > 1 && p.t < 10 {
        c.glint(d * 12 / 100, d * 36 / 100 - p.t as i32 * d / 96, d / 25);
        c.glint(d * 85 / 100, d * 22 / 100 - p.t as i32 * d / 85, d / 23);
    }
}
fn capsule(c: &mut Canvas, r: Rect, radius: i32) {
    for i in r.l..r.r {
        for j in r.t..r.b {
            let xx = i - i.clamp(r.l + radius, r.r - radius);
            let yy = j - j.clamp(r.t + radius, r.b - radius);
            let dist = xx * xx + yy * yy;
            if dist <= radius * radius {
                c.point(
                    i,
                    j,
                    if dist >= (radius - 1) * (radius - 1) {
                        0xff716aab
                    } else {
                        0xff252244
                    },
                );
            }
        }
    }
}
fn classic(c: &mut Canvas, p: Pose, right: bool, scale: i32, down: &str, up: &str) {
    let px = |v| scaled(v, scale);
    let ox = if right { c.w - c.h } else { 0 };
    if c.w > c.h {
        let x = px(if right { 4 } else { 39 });
        capsule(
            c,
            Rect {
                l: x,
                t: px(14),
                r: x + px(139),
                b: px(68),
            },
            px(22),
        );
        let left = x + px(if right { 16 } else { 45 });
        for (y, label) in [(19, format!("↓ {}", down)), (40, format!("↑ {}", up))] {
            text(
                c,
                Rect {
                    l: left,
                    t: px(y),
                    r: left + px(88),
                    b: px(y + 21),
                },
                &label,
                px(12),
                if y == 19 { 0x8ef8d9 } else { 0xaccfff },
                false,
            );
        }
    }
    let by = px(4) - (p.lift() * px(2) as f32).round() as i32;
    c.meter(ox + px(4), by, px(74), p);
    text(
        c,
        Rect {
            l: ox,
            t: by + px(10),
            r: ox + c.h,
            b: by + px(43),
        },
        &format!("{}%", p.load),
        px(20),
        0xffffff,
        true,
    );
    text(
        c,
        Rect {
            l: ox,
            t: by + px(42),
            r: ox + c.h,
            b: by + px(59),
        },
        "内存",
        px(11),
        0xd1fff8,
        true,
    );
}
#[derive(Default)]
pub(super) struct Desktop {
    hwnd: H,
    tip: H,
    art: Vec<u32>,
    key: Option<(Bounds, Pose, bool, i32, String, String)>,
    hint: Option<(i32, i32, String)>,
}
impl Desktop {
    fn hide_tip(&mut self) {
        if self.hint.take().is_some() {
            unsafe {
                ShowWindow(self.tip, 0);
            }
        }
    }
    fn hide(&mut self) {
        self.hide_tip();
        if self.key.take().is_some() {
            unsafe {
                ShowWindow(self.hwnd, 0);
            }
            INPUT.with(|i| {
                let mut m = i.borrow_mut();
                m.cancel(self.hwnd);
                m.entered = None;
            });
        }
    }
    fn tooltip(&mut self, b: Bounds, scale: i32, down: &str, up: &str, load: u32, pet: bool) {
        let hints = HINT.with(|s| s.borrow().clone());
        let body = format!(
            "内存 {load}%    ↓ {down}    ↑ {up}\n{}单击管理内存 · 双击加速 · 右键菜单{}",
            if hints.is_empty() {
                String::new()
            } else {
                format!("{}\n", hints.trim())
            },
            if pet { " · 滚轮缩放" } else { "" }
        );
        let px = |v| scaled(v, scale);
        let w = px(294);
        let h = px(18 + body.lines().count() as i32 * 21);
        let area = monitor(b.middle()).area;
        let x = b.x.min(area.r - w).max(area.l);
        let y = if b.y - h - px(6) >= area.t {
            b.y - h - px(6)
        } else {
            b.y + b.h + px(6)
        };
        if self
            .hint
            .as_ref()
            .is_some_and(|(i, j, s)| (*i, *j) == (x, y) && s == &body)
        {
            return;
        }
        let mut c = Canvas::new(w, h);
        capsule(
            &mut c,
            Rect {
                l: 0,
                t: 0,
                r: w,
                b: h,
            },
            px(12),
        );
        for (i, label) in body.lines().enumerate() {
            text(
                &mut c,
                Rect {
                    l: px(12),
                    t: px(9 + 21 * i as i32),
                    r: w - px(10),
                    b: px(30 + 21 * i as i32),
                },
                label,
                px(12),
                if i == 0 { 0x96fff3 } else { 0xefebff },
                false,
            );
        }
        unsafe {
            if self.tip == 0 {
                self.tip = CreateWindowExW(
                    0x080800a8,
                    wide(CLASS_ORB).as_ptr(),
                    null(),
                    0x88000000,
                    x,
                    y,
                    w,
                    h,
                    self.hwnd,
                    0,
                    GetModuleHandleW(null()),
                    null(),
                );
            }
            if self.tip != 0 {
                if let Some(mut dib) = Dib::new(w, h) {
                    dib.px().copy_from_slice(&c.px);
                    if dib.show(self.tip, Some(Pt { x, y }), 248) {
                        ShowWindow(self.tip, 8);
                        self.hint = Some((x, y, body));
                    }
                }
            }
        }
    }
    pub fn update(
        &mut self,
        owner: H,
        c: Options,
        mut pose: Pose,
        animate: bool,
        down: &str,
        up: &str,
    ) {
        if !c.orb {
            self.hide();
            return;
        }
        let (pressed, entered) = INPUT.with(|i| {
            let a = i.borrow();
            (a.start.is_some(), a.entered)
        });
        if pressed {
            self.hide_tip();
            return;
        }
        let scale = dpi();
        let b = bounds(c, scale);
        if c.hide_full && fullscreen(b.middle()) {
            self.hide();
            return;
        }
        if self.hwnd == 0 {
            register(CLASS_ORB, 8, orb_proc);
            unsafe {
                self.hwnd = CreateWindowExW(
                    0x08080088,
                    wide(CLASS_ORB).as_ptr(),
                    wide("好能吃的大肥龙").as_ptr(),
                    0x80000000,
                    b.x,
                    b.y,
                    b.w,
                    b.h,
                    0,
                    0,
                    GetModuleHandleW(null()),
                    null(),
                );
            }
            if self.hwnd == 0 {
                return;
            }
        }
        INPUT.with(|i| {
            let mut state = i.borrow_mut();
            state.owner = owner;
            state.opts = c;
            state.b = b;
        });
        if let Some(at) = entered {
            let ms = at.elapsed().as_millis();
            if animate && pose.mode < 2 && ms < 1020 {
                pose = Pose::new(pose.load, 1, (ms / 85) as u32);
            }
            if ms >= 460 && pose.mode != 2 {
                self.tooltip(b, scale, down, up, pose.load, c.dragon);
            } else {
                self.hide_tip();
            }
        } else {
            self.hide_tip();
        }
        let speed = c.speed && !c.dragon;
        let key = (
            b,
            pose,
            c.dragon,
            c.opacity,
            if speed {
                down.to_owned()
            } else {
                String::new()
            },
            if speed { up.to_owned() } else { String::new() },
        );
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let mut canvas = Canvas::new(b.w, b.h);
        if c.dragon {
            if self.art.len() != canvas.px.len() {
                self.art = dragon_art(b.w);
            }
            dragon(&mut canvas, &self.art, pose);
        } else {
            classic(&mut canvas, pose, b.right, scale, down, up);
        }
        if let Some(mut dib) = Dib::new(b.w, b.h) {
            dib.px().copy_from_slice(&canvas.px);
            if dib.show(
                self.hwnd,
                Some(Pt { x: b.x, y: b.y }),
                (c.opacity.clamp(45, 100) * 255 / 100) as u8,
            ) {
                if self.key.is_none() {
                    unsafe {
                        ShowWindow(self.hwnd, 8);
                    }
                }
                self.key = Some(key);
            }
        }
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        for h in [self.tip, self.hwnd] {
            if h != 0 {
                unsafe {
                    DestroyWindow(h);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_render_and_dpi() {
        for scale in [96, 120, 144, 192] {
            let mut c = Options::default();
            for size in [84, 126, 204] {
                c.size = size;
                let b = bounds(c, scale);
                assert_eq!(b.w, b.h);
                let mut a = Canvas::new(b.w, b.h);
                let pixels = dragon_art(b.w);
                assert_eq!(pixels.len(), a.px.len(), "missing embedded dragon.ico");
                assert_eq!(pixels[0], 0);
                assert!(
                    pixels[(b.h / 2 * b.w + b.w / 2) as usize] >> 24 > 220,
                    "size {}",
                    b.w
                );
                for phase in [0, 4, 9] {
                    dragon(&mut a, &pixels, Pose::new(48, 1, phase));
                    assert_eq!(a.px[0], 0);
                    assert!(a.px.contains(&0xffffffff));
                }
            }
            c.dragon = false;
            for speed in [true, false] {
                c.speed = speed;
                let b = bounds(c, scale);
                assert_eq!(b.w, scaled(if speed { 184 } else { 82 }, scale));
                let mut a = Canvas::new(b.w, b.h);
                for right in [true, false] {
                    classic(
                        &mut a,
                        Pose::new(99, 2, 4),
                        right,
                        scale,
                        "6.2 MB/s",
                        "150 B/s",
                    );
                    assert_eq!(a.px[0], 0);
                    assert!(a.px.contains(&0xffffffff));
                }
            }
        }
    }
}
