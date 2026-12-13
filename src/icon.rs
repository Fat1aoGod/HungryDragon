//! The square tray sprite from Qingzhou 3.3. All drawing is on the final
//! physical pixel grid, including the digits at 125% and 150% display scale.

const DRAGON: [&[u8; 16]; 16] = [
    b"..Wk....sWl.kW..",
    b".kWl.kksWkk.lWk.",
    b".slWkWlWWWlkWls.",
    b"..kWWlWWWWlWWk..",
    b".ksWlaaWlaalWsRk",
    b".klWvvaaaavvWRzR",
    b".kWlPpaaaapPlWRk",
    b"ksWsraamaaarsWRk",
    b"kWlkbBBBBBbbklWk",
    b"klsbggggggggbslk",
    b"kahddddddddddhak",
    b"kuaddddddddddauk",
    b".kbddddddddddbk.",
    b".kbddddddddddbk.",
    b"..kbddddddddbk..",
    b"....bbbbbbbb....",
];

const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 2, 2],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

fn ink(c: u8, hot: bool) -> u32 {
    let rgb = match c {
        b'k' => 0x2d2149,
        b'W' => 0xfffeff,
        b'l' => 0xebe5ff,
        b's' => 0x9075cb,
        b'a' => 0xffe0c9,
        b'r' => 0xff949f,
        b'm' => 0xa74263,
        b'v' => 0x301454,
        b'P' => 0x733ad6,
        b'p' => 0xc292ff,
        b'R' => 0x8562c2,
        b'z' => 0xfffdff,
        b'h' => 0xfff2db,
        b'u' => 0xd68181,
        b'*' => 0xffec96,
        b'+' => 0x87ffee,
        b'B' => {
            if hot {
                0xffdf87
            } else {
                0x91ffe2
            }
        }
        b'b' => {
            if hot {
                0xff995c
            } else {
                0x9f96ff
            }
        }
        b'g' => {
            if hot {
                0x813c12
            } else {
                0x554489
            }
        }
        b'd' => {
            if hot {
                0x41212a
            } else {
                0x191735
            }
        }
        b'~' => {
            if hot {
                0x8d3c13
            } else {
                0x4d32a1
            }
        }
        _ => return 0,
    };
    0xff00_0000 | rgb
}

fn pose(x: usize, y: usize, mode: u32, phase: u32) -> u8 {
    let c = DRAGON[y][x];
    if !(1..=3).contains(&mode) {
        return c;
    }
    let t = (phase % 12) as usize;
    if c == b'.' {
        // Glints outside the horns, never over the gauge.
        if mode == 3 && ((x == 0 && y == 3 - t % 4) || (x == 15 && y == 3 - (t + 2) % 4)) {
            return if t % 2 == 0 { b'*' } else { b'+' };
        }
        return c;
    }
    let left_eye = x == 4 || x == 5;
    if (y == 5 || y == 6) && (left_eye || x == 10 || x == 11) {
        let blink = match mode {
            1 => left_eye && (1..=3).contains(&t),
            2 => t % 6 == 4,
            _ => t < 9,
        };
        if blink {
            return if y == 6 { b'v' } else { b'a' };
        }
    }
    if mode == 2 && y == 7 && x == 8 && t % 4 < 2 {
        return b'm';
    }
    if x == 14 && y == 5 {
        return if t % 6 < 3 { b'*' } else { b'+' };
    }
    // Light travels in opposite directions on the upper and lower rims.
    if y == 8 || y == 15 {
        let step = if mode == 2 { (2 * t) % 12 } else { t };
        let distance = x.abs_diff(if y == 8 { 2 + step } else { 13 - step });
        if distance < 2 {
            return if distance == 0 {
                b'W'
            } else if mode == 2 {
                b'+'
            } else {
                b'*'
            };
        }
    }
    c
}

/// Return a square of top-down premultiplied BGRA pixels. Pixel art uses only
/// opaque colors and zero, so the same storage can also back a Win32 DIB.
/// Modes: 0 idle, 1 wink, 2 boost, 3 cheer. One phase step is 100 ms.
pub fn pixels(size: i32, percent: i32, mode: u32, phase: u32) -> Vec<u32> {
    let n = size.clamp(16, 128) as usize;
    let level = percent.clamp(-1, 100);
    let hot = level >= 85;
    let grid = |i: usize| (i * n + 8) / 16;
    let water = grid(15) - (level.max(0) as usize * 6 * n) / 1600;
    let mut out = vec![0; n * n];
    for y in 0..16 {
        for x in 0..16 {
            let c = pose(x, y, mode, phase);
            if c == b'.' {
                continue;
            }
            let tint = ink(c, hot);
            for row in grid(y)..grid(y + 1) {
                let color = if c == b'd' && row >= water {
                    ink(b'~', hot)
                } else {
                    tint
                };
                out[row * n + grid(x)..row * n + grid(x + 1)].fill(color);
            }
        }
    }
    let top = grid(10);
    let height = grid(15) - top;
    let width = grid(3);
    let gap = n / 16;
    let mut glyph = |rows: [u8; 5], cols: usize, left: usize, w: usize| {
        for (i, mask) in rows.iter().enumerate() {
            let row = |j: usize| top + (j * height + 2) / 5;
            let col = |j: usize| left + (j * w + cols / 2) / cols;
            for x in 0..cols {
                if mask & (1 << (cols - 1 - x)) == 0 {
                    continue;
                }
                for y in row(i)..row(i + 1) {
                    out[y * n + col(x)..y * n + col(x + 1)].fill(0xffff_ffff);
                }
            }
        }
    };
    match level {
        -1 => glyph([0, 0, 7, 0, 0], 3, (n - width) / 2, width),
        100 => {
            let room = grid(13) - width;
            let zero = width.min((room - 2 - 2 * gap) / 2);
            let one = room - 2 * (zero + gap);
            let mid = width + one + gap;
            glyph([1, 3, 1, 1, 1], 2, width, one);
            glyph(DIGITS[0], 3, mid, zero);
            glyph(DIGITS[0], 3, mid + zero + gap, zero);
        }
        0..=9 => glyph(DIGITS[level as usize], 3, (n - width) / 2, width),
        _ => {
            let first = (n - 2 * width - gap) / 2;
            glyph(DIGITS[level as usize / 10], 3, first, width);
            glyph(DIGITS[level as usize % 10], 3, first + width + gap, width);
        }
    }
    out
}

#[repr(C)]
pub(crate) struct DibHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits: u16,
    compression: u32,
    bytes: u32,
    xppm: i32,
    yppm: i32,
    used: u32,
    important: u32,
}
impl DibHeader {
    pub(crate) fn panel(width: i32, height: i32) -> Self {
        Self {
            size: 40,
            width,
            height: -height,
            planes: 1,
            bits: 32,
            compression: 0,
            bytes: 0,
            xppm: 0,
            yppm: 0,
            used: 0,
            important: 0,
        }
    }
}

#[repr(C)]
struct IconInfo {
    icon: i32,
    x: u32,
    y: u32,
    mask: isize,
    color: isize,
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateDIBSection(
        dc: isize,
        info: *const DibHeader,
        usage: u32,
        bits: *mut *mut u32,
        section: isize,
        offset: u32,
    ) -> isize;
    fn CreateBitmap(width: i32, height: i32, planes: u32, bits: u32, data: *const u8) -> isize;
    fn DeleteObject(obj: isize) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn CreateIconIndirect(info: *const IconInfo) -> isize;
    fn CreateIcon(
        module: isize,
        width: i32,
        height: i32,
        planes: u8,
        bpp: u8,
        and_mask: *const u8,
        xor_mask: *const u8,
    ) -> isize;
}

// A monochrome AND=1/XOR=0 icon also works when the shell ignores blank alpha.
pub fn transparent(size: i32) -> isize {
    let n = size.clamp(16, 128);
    let bytes = (((n + 15) / 16) * 2 * n) as usize;
    unsafe {
        CreateIcon(
            0,
            n,
            n,
            1,
            1,
            vec![255; bytes].as_ptr(),
            vec![0; bytes].as_ptr(),
        )
    }
}

/// Return an owned HICON, or zero on failure. Caller must DestroyIcon it.
#[allow(dead_code)]
pub fn create(size: i32, percent: i32, mode: u32, phase: u32) -> isize {
    let n = size.clamp(16, 128);
    let rgba = pixels(n, percent, mode, phase);
    from_bgra(n, &rgba)
}

pub fn from_bgra(n: i32, rgba: &[u32]) -> isize {
    if !(16..=128).contains(&n) || rgba.len() != (n * n) as usize {
        return 0;
    }
    // Word-aligned monochrome AND mask for legacy non-alpha drawing.
    let stride = ((n as usize + 15) / 16) * 2;
    let mut and_mask = vec![0u8; stride * n as usize];
    for (y, row) in rgba.chunks_exact(n as usize).enumerate() {
        for (x, &color) in row.iter().enumerate() {
            if color == 0 {
                and_mask[y * stride + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    let header = DibHeader {
        size: std::mem::size_of::<DibHeader>() as u32,
        width: n,
        height: -n,
        planes: 1,
        bits: 32,
        compression: 0,
        bytes: 0,
        xppm: 0,
        yppm: 0,
        used: 0,
        important: 0,
    };
    // A top-down 32-bit BI_RGB DIB has no palette and no row padding. Windows
    // copies both bitmaps into the icon, so neither may escape this scope.
    unsafe {
        let mut dest = std::ptr::null_mut();
        let color = CreateDIBSection(0, &header, 0, &mut dest, 0, 0);
        if color == 0 {
            return 0;
        }
        let mut result = 0;
        if !dest.is_null() {
            std::ptr::copy_nonoverlapping(rgba.as_ptr(), dest, rgba.len());
            let mask = CreateBitmap(n, n, 1, 1, and_mask.as_ptr());
            if mask != 0 {
                result = CreateIconIndirect(&IconInfo {
                    icon: 1,
                    x: 0,
                    y: 0,
                    mask,
                    color,
                });
                DeleteObject(mask);
            }
        }
        DeleteObject(color);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_at_every_dpi() {
        for size in [16, 17, 20, 22, 24, 28, 32, 40, 48, 64, 96, 128] {
            let mut labels = std::collections::HashSet::new();
            for pc in -1..=100 {
                let frame = pixels(size, pc, 0, 0);
                assert_eq!(frame.len(), (size * size) as usize);
                assert_eq!(frame[0], 0);
                // Only count the white glyphs, not color or fill-level changes.
                let mask: Vec<_> = frame.iter().map(|p| *p == 0xffff_ffff).collect();
                assert!(labels.insert(mask), "duplicate glyph {pc} at {size}px");
            }
        }
    }

    #[test]
    fn movement_and_warning() {
        assert_eq!(pixels(16, 84, 0, 0)[15 * 16 + 5], 0xff9f_96ff);
        assert_eq!(pixels(16, 85, 0, 0)[15 * 16 + 5], 0xffff_995c);
        for m in 1..=3 {
            let a = pixels(16, 100, m, 0);
            let b = pixels(16, 100, m, 3);
            assert_ne!(a, b);
            assert_eq!(a[160..240], b[160..240]);
            assert_eq!(a, pixels(16, 100, m, 12));
        }
    }

    #[test]
    fn real_win32_handles() {
        #[link(name = "user32")]
        extern "system" {
            fn DestroyIcon(icon: isize) -> i32;
        }
        for size in [16, 20, 24, 32, 48, 64] {
            for m in 0..=3 {
                let icon = create(size, 59, m, 3);
                assert_ne!(icon, 0);
                assert_ne!(unsafe { DestroyIcon(icon) }, 0);
            }
        }
    }
}
