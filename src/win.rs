#![allow(non_snake_case)]
use std::mem::{size_of, zeroed};
use std::ptr::null;
pub type H = isize;
pub fn wide(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Pt {
    pub x: i32,
    pub y: i32,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}
impl Rect {
    pub fn has(&self, p: Pt) -> bool {
        p.x >= self.l && p.x < self.r && p.y >= self.t && p.y < self.b
    }
}
#[repr(C)]
pub struct Monitor {
    pub cb: u32,
    pub full: Rect,
    pub area: Rect,
    pub flags: u32,
}
#[repr(C)]
pub struct Msg {
    pub hwnd: H,
    pub id: u32,
    pub w: usize,
    pub l: isize,
    pub time: u32,
    pub point: Pt,
    pub private: u32,
}
#[repr(C)]
pub struct Class {
    pub style: u32,
    pub proc: unsafe extern "system" fn(H, u32, usize, isize) -> isize,
    pub cls: i32,
    pub extra: i32,
    pub module: H,
    pub icon: H,
    pub cursor: H,
    pub bg: H,
    pub menu: *const u16,
    pub name: *const u16,
}
#[repr(C)]
pub struct Paint {
    pub dc: H,
    erase: i32,
    pub rect: Rect,
    restore: i32,
    inc: i32,
    bytes: [u8; 32],
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Memory {
    pub length: u32,
    pub load: u32,
    pub total: u64,
    pub free: u64,
    other: [u64; 5],
}
impl Memory {
    pub fn read() -> Self {
        let mut m = Memory {
            length: size_of::<Self>() as u32,
            ..Default::default()
        };
        unsafe { GlobalMemoryStatusEx(&mut m) };
        m
    }
}
#[repr(C)]
struct Nid {
    size: u32,
    hwnd: H,
    id: u32,
    flags: u32,
    callback: u32,
    icon: H,
    tip: [u16; 128],
    state: u32,
    mask: u32,
    info: [u16; 256],
    version: u32,
    title: [u16; 64],
    info_flags: u32,
    guid: [u8; 16],
    balloon: H,
}
#[repr(C)]
struct Identifier {
    size: u32,
    hwnd: H,
    id: u32,
    guid: [u8; 16],
}
#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(action: u32, nid: *const Nid) -> i32;
    fn Shell_NotifyIconGetRect(id: *const Identifier, r: *mut Rect) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> H;
    fn GlobalMemoryStatusEx(mem: *mut Memory) -> i32;
    pub fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    pub fn CreateMutexW(sa: *const u8, own: i32, name: *const u16) -> H;
    pub fn GetLastError() -> u32;
}
#[link(name = "user32")]
extern "system" {
    pub fn GetForegroundWindow() -> H;
    pub fn GetWindowThreadProcessId(hwnd: H, pid: *mut u32) -> u32;
    pub fn GetClassNameW(w: H, buffer: *mut u16, n: i32) -> i32;
    pub fn GetCursorPos(pt: *mut Pt) -> i32;
    pub fn GetSystemMetrics(n: i32) -> i32;
    pub fn GetDpiForSystem() -> u32;
    pub fn MonitorFromPoint(pt: Pt, flag: u32) -> H;
    pub fn GetMonitorInfoW(m: H, info: *mut Monitor) -> i32;
    pub fn RegisterClassW(c: *const Class) -> u16;
    pub fn RegisterWindowMessageW(s: *const u16) -> u32;
    pub fn CreateWindowExW(
        ex: u32,
        cls: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: H,
        menu: H,
        inst: H,
        data: *const u8,
    ) -> H;
    pub fn SetWindowRgn(w: H, r: H, redraw: i32) -> i32;
    pub fn DefWindowProcW(w: H, m: u32, wp: usize, lp: isize) -> isize;
    pub fn GetMessageW(m: *mut Msg, w: H, from: u32, to: u32) -> i32;
    pub fn TranslateMessage(m: *const Msg) -> i32;
    pub fn DispatchMessageW(m: *const Msg) -> isize;
    pub fn PostQuitMessage(code: i32);
    pub fn PostMessageW(w: H, msg: u32, wp: usize, lp: isize) -> i32;
    pub fn LoadCursorW(instance: H, name: *const u16) -> H;
    pub fn SetCursor(cur: H) -> H;
    pub fn LoadImageW(instance: H, name: *const u16, kind: u32, cx: i32, cy: i32, flags: u32) -> H;
    pub fn DestroyIcon(h: H) -> i32;
    pub fn DrawIconEx(
        dc: H,
        x: i32,
        y: i32,
        h: H,
        cx: i32,
        cy: i32,
        i: u32,
        bg: H,
        flags: u32,
    ) -> i32;
    pub fn SetTimer(w: H, id: usize, ms: u32, callback: usize) -> usize;
    pub fn KillTimer(w: H, id: usize) -> i32;
    pub fn ShowWindow(w: H, cmd: i32) -> i32;
    pub fn SetWindowPos(w: H, after: H, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    pub fn InvalidateRect(w: H, r: *const Rect, erase: i32) -> i32;
    pub fn BeginPaint(w: H, p: *mut Paint) -> H;
    pub fn EndPaint(w: H, p: *const Paint) -> i32;
    pub fn DrawTextW(h: H, text: *const u16, n: i32, r: *mut Rect, fmt: u32) -> i32;
    pub fn CreatePopupMenu() -> H;
    pub fn AppendMenuW(menu: H, flags: u32, n: usize, text: *const u16) -> i32;
    pub fn SetForegroundWindow(w: H) -> i32;
    pub fn TrackPopupMenu(m: H, flags: u32, x: i32, y: i32, res: i32, w: H, r: *const Rect) -> i32;
    pub fn DestroyMenu(menu: H) -> i32;
    pub fn FindWindowW(cls: *const u16, title: *const u16) -> H;
}
#[link(name = "gdi32")]
extern "system" {
    pub fn CreateRoundRectRgn(l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> H;
    pub fn DeleteObject(obj: H) -> i32;
    pub fn CreateCompatibleDC(dc: H) -> H;
    pub fn DeleteDC(dc: H) -> i32;
    pub fn BitBlt(
        dst: H,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: H,
        sx: i32,
        sy: i32,
        rop: u32,
    ) -> i32;
    pub fn SelectObject(dc: H, obj: H) -> H;
    pub fn SetTextColor(dc: H, color: u32) -> u32;
    pub fn SetBkMode(dc: H, mode: i32) -> i32;
    pub fn CreateFontW(
        h: i32,
        w: i32,
        esc: i32,
        orient: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        cs: u32,
        precision: u32,
        clip: u32,
        qual: u32,
        family: u32,
        name: *const u16,
    ) -> H;
    pub fn CreateDIBSection(
        dc: H,
        info: *const crate::icon::DibHeader,
        usage: u32,
        bits: *mut *mut u32,
        section: H,
        offset: u32,
    ) -> H;
    pub fn GdiFlush() -> i32;
}
pub const TRAY: u32 = 0x8051;
pub const OPEN: u32 = 0x8052;
pub const HIDE: u32 = 0x8053;
pub const CLASS: &str = "Qingzhou.Rust.Panel.4";
pub fn notify(w: H, action: u32, icon: H, percent: u32) -> bool {
    let mut n: Nid = unsafe { zeroed() };
    n.size = size_of::<Nid>() as u32;
    n.hwnd = w;
    n.id = 1;
    if action != 2 {
        n.flags = 1 | 2 | 4;
        n.callback = TRAY;
        n.icon = icon;
        let text = wide(&format!(
            "好能吃的大肥龙 · Rust   内存 {percent}%\n双击按当前模式加速 · 右键菜单"
        ));
        n.tip[..text.len()].copy_from_slice(&text);
    }
    unsafe { Shell_NotifyIconW(action, &n) != 0 }
}
pub fn cursor() -> Pt {
    let mut p = Pt::default();
    unsafe { GetCursorPos(&mut p) };
    p
}
pub fn tray_bounds(w: H) -> Rect {
    let id = Identifier {
        size: size_of::<Identifier>() as u32,
        hwnd: w,
        id: 1,
        guid: [0; 16],
    };
    let mut r = Rect::default();
    if unsafe { Shell_NotifyIconGetRect(&id, &mut r) } != 0 {
        let p = cursor();
        r = Rect {
            l: p.x - 10,
            t: p.y - 10,
            r: p.x + 10,
            b: p.y + 10,
        };
    }
    r
}
pub fn foreground() -> u32 {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut id = 0;
        let mut s = [0u16; 96];
        if hwnd == 0 || GetWindowThreadProcessId(hwnd, &mut id) == 0 || id == std::process::id() {
            return 0;
        }
        let len = GetClassNameW(hwnd, s.as_mut_ptr(), 96);
        match String::from_utf16_lossy(&s[..len.max(0) as usize]).as_str() {
            "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland" => 0,
            _ => id,
        }
    }
}

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(w: H, text: *const u16, title: *const u16, flags: u32) -> i32;
    fn OpenClipboard(w: H) -> i32;
    fn EmptyClipboard() -> i32;
    fn CloseClipboard() -> i32;
    fn SetClipboardData(fmt: u32, data: H) -> H;
    pub fn GetAsyncKeyState(v: i32) -> i16;
}
#[link(name = "kernel32")]
extern "system" {
    fn GlobalAlloc(flags: u32, n: usize) -> H;
    fn GlobalFree(h: H) -> H;
    fn GlobalLock(h: H) -> *mut u16;
    fn GlobalUnlock(h: H) -> i32;
}
pub fn clipboard(w: H, s: &str) -> bool {
    unsafe {
        let v = wide(s);
        let data = GlobalAlloc(2, v.len() * 2);
        if data == 0 {
            return false;
        }
        let dst = GlobalLock(data);
        if dst.is_null() {
            GlobalFree(data);
            return false;
        }
        std::ptr::copy_nonoverlapping(v.as_ptr(), dst, v.len());
        GlobalUnlock(data);
        if OpenClipboard(w) == 0 {
            GlobalFree(data);
            return false;
        }
        let ok = EmptyClipboard() != 0 && SetClipboardData(13, data) != 0;
        CloseClipboard();
        if !ok {
            GlobalFree(data);
        }
        ok
    }
}
pub fn info(w: H, title: &str, msg: &str) {
    unsafe {
        MessageBoxW(w, wide(msg).as_ptr(), wide(title).as_ptr(), 0x40);
    }
}
pub fn confirm(w: H, title: &str, msg: &str) -> bool {
    unsafe { MessageBoxW(w, wide(msg).as_ptr(), wide(title).as_ptr(), 0x134) == 6 }
}
pub fn menu(w: H, prefs: &crate::prefs::Prefs) -> i32 {
    unsafe {
        let p = cursor();
        let m = CreatePopupMenu();
        if m == 0 {
            return 0;
        }
        let o = prefs.opt;
        let mode = crate::prefs::idx(prefs.mode);
        for (id, name, checked) in [
            (1, "加速面板", false),
            (2, "一键加速", false),
            (5, "整机回收…", false),
            (10, "可选关闭…", false),
            (8, "加速记录", false),
            (0, "", false),
            (22, "强力模式", mode == 2),
            (21, "游戏模式", mode == 1),
            (20, "普通模式", mode == 0),
            (23, "空闲后台 · 按需自动回收", prefs.adaptive),
            (0, "", false),
            (14, "任务栏 · 像素龙娘", o.pet),
            (15, "任务栏 · 内嵌显示", o.embedded),
            (16, "桌面 · 白龙娘抱球", o.orb && o.dragon),
            (17, "桌面 · 经典悬浮球", o.orb && !o.dragon),
            (18, "只留任务栏", !o.orb),
            (0, "", false),
            (6, "电脑概览", false),
            (11, "内存加速", false),
            (3, "节点流量", false),
            (12, "断网急救", false),
            (13, "系统工具", false),
            (7, "偏好设置", false),
            (0, "", false),
            (4, "退出好能吃的大肥龙", false),
        ] {
            AppendMenuW(
                m,
                if id == 0 {
                    0x800
                } else if checked {
                    8
                } else {
                    0
                },
                id,
                wide(name).as_ptr(),
            );
        }
        SetForegroundWindow(w);
        let selected = TrackPopupMenu(m, 0x102, p.x, p.y, 0, w, null());
        DestroyMenu(m);
        PostMessageW(w, 0, 0, 0);
        selected
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn abi() {
        assert_eq!(size_of::<Nid>(), 976);
        assert_eq!(size_of::<Identifier>(), 40);
        assert_eq!(size_of::<Memory>(), 64);
        assert_eq!(size_of::<Msg>(), 48);
    }
}
