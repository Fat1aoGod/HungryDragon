//! 24 × 36 physical sprite from TrayMeter.cs. Digits stay aligned to device pixels.
use super::*;
const DRAGON: [&[u8; 24]; 24] = [
    b"....k.......kwwk...k....",
    b"...kWk....kwWsk.k.kWk...",
    b"..kwl....kWwk.....slwk..",
    b"..kWls.kllWWlllk..lWWk..",
    b"..klsWlWWWWWWWWWllWlsk..",
    b"...slWWWwWWWwWWWWwwsk...",
    b"..kwWWWwlWWWWlWWWWRkRk..",
    b"..kWwlWslwWwwalWwRRWRRk.",
    b".kwWlsaaaaWlaaaawWkRklk.",
    b".kWlavvvvasaavvvvawWkwk.",
    b".kWlaPWpaaaaaapWPalWWsk.",
    b".kwWaPppaaaaaappPaWwlwk.",
    b".kWlarrraaammaarrrawWlk.",
    b"ksWwlaaaaaaraaaaalwWllsk",
    b"kwWllsllaaaaaalllsllWlwk",
    b"klWwlsksllwwlllsklllwWlk",
    b"kswllkRRwwwwwwwwRRkllwsk",
    b".kWlkRwwllssssllwwRklWk.",
    b".kskRwwsssssssssswwRksk.",
    b"..kRlwsssssssssssswlRk..",
    b"....klsssssssssssslk....",
    b"....kssssssssssssssk....",
    b"....kssssssssssssssk....",
    b"....kssssssssssssssk....",
];
const HANDS: [&[u8]; 6] = [
    b"..kkkk",
    b"..klaak",
    b".klahhak",
    b".klaaak",
    b"..krrk",
    b"...kk",
];
const DIGITS: [[u8; 7]; 10] = [
    [14, 17, 17, 17, 17, 17, 14],
    [4, 12, 4, 4, 4, 4, 14],
    [14, 17, 1, 2, 4, 8, 31],
    [30, 1, 1, 14, 1, 1, 30],
    [2, 6, 10, 18, 31, 2, 2],
    [31, 16, 16, 30, 1, 1, 30],
    [14, 16, 16, 30, 17, 17, 14],
    [31, 1, 2, 4, 4, 8, 8],
    [14, 17, 17, 14, 17, 17, 14],
    [14, 17, 17, 15, 1, 1, 14],
];
fn ink(c: u8) -> u32 {
    0xFF000000
        | match c {
            b'W' => 0xffffff,
            b'w' => 0xf3efff,
            b'l' => 0xd8c8fb,
            b's' => 0x9275c1,
            b'k' => 0x342350,
            b'v' => 0x371b53,
            b'P' => 0x6236b6,
            b'p' => 0xbaa0ff,
            b'R' => 0x9058c8,
            b'a' => 0xffe2d1,
            b'r' => 0xff9aa4,
            b'h' => 0xfff2df,
            _ => 0x9c405e,
        }
}
fn expression(x: i32, y: i32, p: Pose, c: u8) -> u8 {
    let wink = p.mode == 1 && (2..=5).contains(&p.t);
    let smile = p.mode == 3 && (1..=10).contains(&p.t);
    if (9..=11).contains(&y) {
        let k = x - if x >= 13 { 13 } else { 5 };
        if (0..=3).contains(&k) {
            if smile || wink && x < 10 {
                return if y == if k == 1 || k == 2 { 9 } else { 10 } {
                    b'v'
                } else {
                    b'a'
                };
            }
            if p.mode == 2 && p.t % 6 == 5 {
                return if y == 10 { b'v' } else { b'a' };
            }
        }
    }
    if (12..=13).contains(&y) && (10..=13).contains(&x) {
        let center = x == 11 || x == 12;
        if p.mode == 2 && p.t % 6 < 3 {
            return if y == 12 || center { b'm' } else { b'a' };
        }
        if smile || p.mode == 1 && (2..=8).contains(&p.t) {
            return if center == (y == 13) { b'm' } else { b'a' };
        }
    }
    if (2..=6).contains(&(p.t % 10)) && x == 19 && y == 7 {
        return b'h';
    }
    c
}

pub(super) struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}
impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        Self {
            w,
            h,
            px: vec![0; (w * h) as usize],
        }
    }
    pub fn point(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && x < self.w && y >= 0 && y < self.h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }
    fn fill(&mut self, x: i32, y: i32, r: i32, b: i32, color: u32) {
        for j in y..b {
            for i in x..r {
                self.point(i, j, color);
            }
        }
    }
    fn stamp(&mut self, ox: i32, oy: i32, s: f32, hands: bool, p: Pose) {
        let scaled = |v: i32| (v as f32 * s).round() as i32;
        for y in 0..if hands { 6 } else { 24 } {
            let row: &[u8] = if hands { HANDS[y] } else { DRAGON[y] };
            for (x, &c) in row.iter().enumerate() {
                let x = x as i32;
                let y = y as i32;
                let c = if hands { c } else { expression(x, y, p, c) };
                if c == b'.' {
                    continue;
                }
                let a = ox + scaled(x);
                let b = ox + scaled(x + 1);
                let t = oy + scaled(y);
                let u = oy + scaled(y + 1);
                self.fill(a, t, b, u, ink(c));
                if hands {
                    self.fill(self.w - b, t, self.w - a, u, ink(c));
                }
            }
        }
    }
    fn digits(&mut self, x: i32, y: i32, n: i32, level: u32) {
        let h = (7 * n + 8) / 16;
        let gap = ((n + 8) / 16).max(1);
        let cols = if level == 100 { 3 } else { 5 };
        let count = if level == 100 {
            3
        } else if level >= 10 {
            2
        } else {
            1
        };
        let width = (cols * n + 8) / 16;
        let left = x + (n - width * count - gap * (count - 1)) / 2;
        let top = y + (n - h + 1) / 2;
        for pad in [(n / 24).max(1), 0] {
            for d in 0..count {
                let glyph = if level == 100 {
                    if d == 0 {
                        [2, 6, 2, 2, 2, 2, 7]
                    } else {
                        [7, 5, 5, 5, 5, 5, 7]
                    }
                } else {
                    DIGITS[if count == 2 && d == 0 {
                        level / 10
                    } else {
                        level % 10
                    } as usize]
                };
                let start = left + d * (width + gap);
                for i in 0..7 {
                    for j in 0..cols {
                        if glyph[i as usize] & (1 << (cols - 1 - j)) != 0 {
                            let cx = |k| start + (k * width + cols / 2) / cols;
                            let cy = |k| top + (k * h + 3) / 7;
                            self.fill(
                                cx(j) - pad,
                                cy(i) - pad,
                                cx(j + 1) + pad,
                                cy(i + 1) + pad,
                                if pad == 0 { 0xffffffff } else { 0xff171e2f },
                            );
                        }
                    }
                }
            }
        }
    }
    pub fn meter(&mut self, ox: i32, oy: i32, n: i32, p: Pose) {
        let r = n as f32 / 2.;
        let hot = p.load >= 85;
        let level = p.load as f32 / 100.;
        let line = (r * 0.145).clamp(1., 3.5);
        for y in 0..n {
            for x in 0..n {
                let dx = x as f32 + 0.5 - r;
                let dy = y as f32 + 0.5 - r;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist > r + 0.25 {
                    continue;
                }
                let arc = (dx.atan2(-dy) / std::f32::consts::TAU + 1.) % 1.;
                let water_y = r * (1. - 2. * level)
                    + (dx / r * std::f32::consts::PI).sin()
                        * r
                        * 0.085
                        * if p.mode == 2 {
                            (p.phase() * 12.56637).cos() * 2.
                        } else {
                            1.
                        };
                let rgb = if dist >= r - line {
                    let tip = (p.phase() - arc + 1.) % 1.;
                    let tail = if p.mode == 2 { tip % 0.5 } else { tip };
                    if p.mode != 0 && tail < 0.06 {
                        0xffffff
                    } else if p.mode != 0 && tail < 0.23 {
                        if p.mode == 2 {
                            0x75fff7
                        } else {
                            0xffdf87
                        }
                    } else if arc < level {
                        if hot {
                            0xffe391
                        } else {
                            0x62ffe4
                        }
                    } else if hot {
                        0xffaf68
                    } else {
                        0xbeabff
                    }
                } else if p.load > 0 && dy >= water_y {
                    if hot {
                        mix(0xd67235, 0x8a293e, y, n)
                    } else {
                        mix(0x8065e6, 0x3e3394, y, n)
                    }
                } else {
                    mix(0x363064, 0x17132b, y, n)
                };
                let a = ((r + 0.25 - dist).clamp(0., 1.) * 255.) as u32;
                let u = x + ox;
                let v = y + oy;
                if (0..self.w).contains(&u) && (0..self.h).contains(&v) {
                    let i = (v * self.w + u) as usize;
                    self.px[i] = over(self.px[i], rgb, a);
                }
            }
        }
    }
    pub fn glint(&mut self, x: i32, y: i32, r: i32) {
        for k in -r..=r {
            self.point(x + k, y, 0xff91ffed);
            self.point(x, y + k, 0xff91ffed);
        }
        self.point(x, y, 0xfffff6d4);
    }
}
fn mix(a: u32, b: u32, t: i32, n: i32) -> u32 {
    let w = (t * 255 / n) as u32;
    over(a | 0xff000000, b, w) & 0xffffff
}
pub fn over(bg: u32, fg: u32, a: u32) -> u32 {
    let chan = |k: u32| ((((bg >> k) & 255) * (255 - a) + ((fg >> k) & 255) * a + 127) / 255) << k;
    chan(0) | chan(8) | chan(16) | ((a + (bg >> 24) * (255 - a) / 255) << 24)
}
pub(super) fn sprite(w: i32, h: i32, pet: bool, p: Pose) -> Vec<u32> {
    let mut dst = Canvas::new(w, h);
    let mut scale = (w as f32 / 24.).min(h as f32 / 40.);
    if scale < 1. {
        scale = (w as f32 / 24.).min(h as f32 / 36.).min(1.)
    }
    let round = |k: i32| (scale * k as f32).round() as i32;
    let left = (w - round(24)) / 2;
    let top = (h - round(36)) / 2;
    if pet {
        dst.stamp(
            left,
            top - (p.lift() * scale * 2.).round().max(0.) as i32,
            scale,
            false,
            p,
        );
    }
    let n = if pet || h > w {
        round(20).max(16).min(w.min(h))
    } else {
        w
    };
    let bx = (w - n) / 2;
    let by = if pet { top + round(16) } else { (h - n) / 2 };
    dst.meter(bx, by, n, p);
    let pad = if h > w {
        ((n - 16) / 2).min(round(2)).max(0)
    } else {
        0
    };
    dst.digits(bx + pad, by + pad, n - 2 * pad, p.load);
    if pet {
        let grip = if p.mode == 2 || (p.mode != 0 && (2..=10).contains(&p.t)) {
            round(1)
        } else {
            0
        };
        dst.stamp(
            left + grip,
            top + round(17) - grip - i32::from(p.mode == 2 && p.t % 6 < 3),
            scale,
            true,
            p,
        );
    }
    if p.mode != 0 && h > w && (1..=10).contains(&p.t) {
        let d = (round(if p.mode == 3 { 9 } else { 5 }) * p.t as i32) / 11;
        dst.glint(
            round(1),
            h * 2 / 3 - d,
            if (2..=6).contains(&p.t) { round(1) } else { 0 },
        );
        dst.glint(
            w - round(2),
            h * 9 / 10 - d,
            if (5..=8).contains(&p.t) { round(1) } else { 0 },
        );
    }
    dst.px
}
