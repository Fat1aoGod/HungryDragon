//! Local EXE resource icons only. No shell association handlers, COM providers,
//! file execution, remote volumes, symbolic links or reparse-point traversal.
use super::*;
use std::{cell::RefCell, collections::VecDeque};
#[link(name = "kernel32")]
extern "system" {
    fn GetFileAttributesW(path: *const u16) -> u32;
}
#[link(name = "user32")]
extern "system" {
    fn PrivateExtractIconsW(
        path: *const u16,
        index: i32,
        width: i32,
        height: i32,
        icons: *mut Handle,
        ids: *mut u32,
        n: u32,
        flags: u32,
    ) -> u32;
    fn DrawIconEx(
        dc: Handle,
        x: i32,
        y: i32,
        icon: Handle,
        width: i32,
        height: i32,
        frame: u32,
        brush: Handle,
        flags: u32,
    ) -> i32;
    fn DestroyIcon(icon: Handle) -> i32;
}
struct Icon(Handle);
impl Drop for Icon {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DestroyIcon(self.0);
            }
        }
    }
}
fn wide_local(path: &str) -> Option<Vec<u16>> {
    let b = path.as_bytes();
    if !(7..=2048).contains(&b.len())
        || !b[0].is_ascii_alphabetic()
        || &b[1..3] != br":\"
        || !path.to_ascii_lowercase().ends_with(".exe")
        || path[3..].contains([':', '/', '\0', '%', '?', '*', '"'])
    {
        return None;
    }
    let mut buf = vec![b[0] as u16, 58, 92, 0];
    if unsafe { GetDriveTypeW(buf.as_ptr()) } != 3 {
        return None;
    }
    buf.pop();
    for c in path[3..].split('\\') {
        if c.is_empty() || c.ends_with(['.', ' ']) {
            return None;
        }
        if buf.len() > 3 {
            buf.push(92)
        }
        buf.extend(c.encode_utf16());
        buf.push(0);
        let flags = unsafe { GetFileAttributesW(buf.as_ptr()) };
        if flags == u32::MAX || flags & 0x400 != 0 {
            return None;
        }
        buf.pop();
    }
    buf.push(0);
    Some(buf)
}
fn extract(path: &str) -> Icon {
    let Some(path) = wide_local(path) else {
        return Icon(0);
    };
    let mut h = Icon(0);
    let mut index = 0;
    let got = unsafe { PrivateExtractIconsW(path.as_ptr(), 0, 32, 32, &mut h.0, &mut index, 1, 0) };
    if got == 1 {
        h
    } else {
        Icon(0)
    }
}
// UI-thread owned handles. Cache negative results too so repeated WM_PAINT
// calls on a program with no icon don't trigger any more disk reads.
thread_local! {static CACHE:RefCell<VecDeque<(String,Icon)>>=const{RefCell::new(VecDeque::new())};}
pub fn paint_icon(dc: isize, path: &str, x: i32, y: i32, size: i32) -> bool {
    if dc == 0 || path.is_empty() || !(1..=256).contains(&size) {
        return false;
    }
    CACHE.with(|cache| {
        let Ok(mut entries) = cache.try_borrow_mut() else {
            return false;
        };
        let old = entries.iter().position(|(name, _)| name == path);
        let pair = old
            .and_then(|i| entries.remove(i))
            .unwrap_or_else(|| (path.into(), extract(path)));
        let h = pair.1 .0;
        entries.push_front(pair);
        entries.truncate(64);
        h != 0 && unsafe { DrawIconEx(dc, x, y, h, size, size, 0, 0, 3) != 0 }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_nonlocal_icon_paths() {
        for p in [
            r"\\server\share\app.exe",
            r"\\?\UNC\foo\bar.exe",
            r"C:app.exe",
            r"C:\..\app.exe",
            r"c:\Windows\notepad.exe:stream.exe",
            r"%SystemRoot%\explorer.exe",
            r"c:\demo.lnk",
        ] {
            assert!(wide_local(p).is_none())
        }
    }
    #[test]
    fn executable_has_native_icon() {
        #[link(name = "gdi32")]
        extern "system" {
            fn CreateCompatibleDC(dc: Handle) -> Handle;
            fn CreateBitmap(w: i32, h: i32, planes: u32, bits: u32, pixels: *const u8) -> Handle;
            fn SelectObject(dc: Handle, o: Handle) -> Handle;
            fn DeleteObject(o: Handle) -> i32;
            fn DeleteDC(dc: Handle) -> i32;
        }
        let exe =
            std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("explorer.exe");
        unsafe {
            let dc = CreateCompatibleDC(0);
            let surface = CreateBitmap(32, 32, 1, 32, std::ptr::null());
            assert_ne!(surface, 0);
            assert_ne!(dc, 0);
            let old = SelectObject(dc, surface);
            let painted = paint_icon(dc, &exe.to_string_lossy(), 0, 0, 24)
                && paint_icon(dc, &exe.to_string_lossy(), 0, 0, 20);
            SelectObject(dc, old);
            DeleteObject(surface);
            DeleteDC(dc);
            assert!(painted);
            CACHE.with(|c| assert_eq!(c.borrow().len(), 1));
        }
    }
}
