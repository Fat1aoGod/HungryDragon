//! The sky and dragon come from 3.3's actual NightSky and Dragon renderers,
//! baked at 192 dpi. Only artwork is embedded. Text and controls remain live.
//! Decode on demand, then keep fitted, premultiplied DIBs on their owning thread.
use crate::icon::DibHeader;
use crate::win::{CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, H};
use std::{cell::RefCell, mem::zeroed, ptr::null_mut};

#[repr(C)]
struct Startup {
    version: u32,
    callback: usize,
    no_worker: i32,
    no_external: i32,
}
#[repr(C)]
struct Bits {
    w: u32,
    h: u32,
    stride: i32,
    format: i32,
    scan: *mut u8,
    reserved: usize,
}
#[repr(C)]
struct Stream {
    vt: *const StreamVtable,
}
#[repr(C)]
struct StreamVtable {
    query: usize,
    retain: usize,
    release: unsafe extern "system" fn(*mut Stream) -> u32,
}

#[link(name = "shlwapi")]
extern "system" {
    fn SHCreateMemStream(start: *const u8, size: u32) -> *mut Stream;
}
#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(token: *mut usize, params: *const Startup, output: usize) -> i32;
    fn GdiplusShutdown(token: usize);
    fn GdipLoadImageFromStream(stream: *mut Stream, image: *mut H) -> i32;
    fn GdipDisposeImage(image: H) -> i32;
    fn GdipBitmapLockBits(
        bmp: H,
        rect: *const [i32; 4],
        mode: u32,
        format: i32,
        bits: *mut Bits,
    ) -> i32;
    fn GdipBitmapUnlockBits(bmp: H, bits: *mut Bits) -> i32;
}
#[link(name = "msimg32")]
extern "system" {
    fn AlphaBlend(
        dst: H,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: H,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        blend: u32,
    ) -> i32;
}
const PARGB: i32 = 0x000e200b;
struct Source {
    w: usize,
    h: usize,
    rgba: Vec<u32>,
}
impl Source {
    fn png(data: &[u8], w: usize, h: usize) -> Option<Self> {
        if data.len() < 24
            || u32::from_be_bytes(data[16..20].try_into().ok()?) as usize != w
            || u32::from_be_bytes(data[20..24].try_into().ok()?) as usize != h
        {
            return None;
        }
        let mut token = 0usize;
        let mut out = None;
        unsafe {
            if GdiplusStartup(
                &mut token,
                &Startup {
                    version: 1,
                    callback: 0,
                    no_worker: 0,
                    no_external: 1,
                },
                0,
            ) != 0
            {
                return None;
            }
            let stream = SHCreateMemStream(data.as_ptr(), data.len() as u32);
            if !stream.is_null() {
                let mut image = 0;
                if GdipLoadImageFromStream(stream, &mut image) == 0 && image != 0 {
                    let mut bits: Bits = zeroed();
                    if GdipBitmapLockBits(image, &[0, 0, w as i32, h as i32], 1, PARGB, &mut bits)
                        == 0
                    {
                        if !bits.scan.is_null()
                            && bits.w as usize == w
                            && bits.h as usize == h
                            && bits.stride.unsigned_abs() as usize >= w * 4
                        {
                            let mut rgba = vec![0u32; w * h];
                            for y in 0..h {
                                std::ptr::copy_nonoverlapping(
                                    bits.scan.offset(y as isize * bits.stride as isize),
                                    rgba.as_mut_ptr().add(y * w).cast::<u8>(),
                                    w * 4,
                                );
                            }
                            out = Some(Self { w, h, rgba });
                        }
                        GdipBitmapUnlockBits(image, &mut bits);
                    }
                    GdipDisposeImage(image);
                }
                ((*(*stream).vt).release)(stream);
            }
            GdiplusShutdown(token);
        }
        out
    }
    // Average each destination pixel's footprint in premultiplied space.
    // Especially important for the tiny side badge and transparent hair.
    fn scaled(&self, w: i32, h: i32) -> Option<Surface> {
        let dst = Surface::new(w, h)?;
        let src = &self.rgba;
        let target = unsafe { std::slice::from_raw_parts_mut(dst.bits, (w * h) as usize) };
        let (w, h) = (w as usize, h as usize);
        if w == self.w && h == self.h {
            target.copy_from_slice(src);
            return Some(dst);
        }
        let n = (self.w * self.h) as u32;
        for y in 0..h {
            let top = y * self.h;
            let bottom = top + self.h;
            for x in 0..w {
                let left = x * self.w;
                let right = left + self.w;
                let mut t = [0u32; 4];
                for j in top / h..bottom.div_ceil(h) {
                    let dy = bottom.min((j + 1) * h) - top.max(j * h);
                    for i in left / w..right.div_ceil(w) {
                        let dx = right.min((i + 1) * w) - left.max(i * w);
                        let area = (dx * dy) as u32;
                        let v = src[j * self.w + i];
                        for (k, n) in t.iter_mut().enumerate() {
                            *n += ((v >> (k * 8)) & 255) * area;
                        }
                    }
                }
                target[y * w + x] = u32::from_le_bytes(t.map(|v| ((v + n / 2) / n) as u8));
            }
        }
        Some(dst)
    }
}
struct Surface {
    dc: H,
    bmp: H,
    old: H,
    bits: *mut u32,
    w: i32,
    h: i32,
}
impl Surface {
    fn new(w: i32, h: i32) -> Option<Self> {
        if !(1..=4096).contains(&w) || !(1..=2048).contains(&h) {
            return None;
        }
        unsafe {
            let mut s = Self {
                dc: CreateCompatibleDC(0),
                bmp: 0,
                old: 0,
                bits: null_mut(),
                w,
                h,
            };
            if s.dc == 0 {
                return None;
            }
            s.bmp = CreateDIBSection(s.dc, &DibHeader::panel(w, h), 0, &mut s.bits, 0, 0);
            if s.bmp == 0 || s.bits.is_null() {
                return None;
            }
            s.old = SelectObject(s.dc, s.bmp);
            if s.old == 0 || s.old == -1 {
                return None;
            }
            Some(s)
        }
    }
    fn draw(&self, dc: H, x: i32, y: i32) {
        unsafe {
            AlphaBlend(
                dc, x, y, self.w, self.h, self.dc, 0, 0, self.w, self.h, 0x01ff0000,
            );
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if self.old != 0 && self.old != -1 {
                SelectObject(self.dc, self.old);
            }
            if self.bmp != 0 {
                DeleteObject(self.bmp);
            }
            if self.dc != 0 {
                DeleteDC(self.dc);
            }
        }
    }
}

const PET: &[u8] = include_bytes!("../assets/pet.png");
const GEMS: &[u8] = include_bytes!("../assets/gems.png");
#[derive(Default)]
struct Cache {
    sky: Option<Surface>,
    hero: Option<Surface>,
    receipt: Option<Surface>,
    badge: Option<Surface>,
    dragon: Option<Source>,
    gem: Option<Source>,
    actor: Option<(u32, Surface)>,
}
thread_local! {static CACHE:RefCell<Cache>=RefCell::new(Cache::default());}
/// Release decoded artwork and native bitmaps when closing this thread's panel.
#[allow(dead_code)]
pub fn release() {
    CACHE.with(|c| {
        if let Ok(mut store) = c.try_borrow_mut() {
            *store = Cache::default();
        }
    });
}
pub fn blit(dc: isize, name: &str, x: i32, y: i32, w: i32, h: i32) {
    if dc == 0 || w <= 0 || h <= 0 {
        return;
    }
    CACHE.with(|c| {
        let Ok(mut s) = c.try_borrow_mut() else {
            return;
        };
        let (cached, png, sw, sh): (&mut Option<Surface>, &[u8], usize, usize) = match name {
            "hero" => (&mut s.hero, include_bytes!("../assets/hero.png"), 1348, 340),
            "sky" => (&mut s.sky, include_bytes!("../assets/sky.png"), 760, 328),
            "receipt" => (
                &mut s.receipt,
                include_bytes!("../assets/receipt.png"),
                676,
                220,
            ),
            "pet" => (&mut s.badge, PET, 308, 308),
            _ => return,
        };
        if cached.as_ref().is_none_or(|old| old.w != w || old.h != h) {
            *cached = Source::png(png, sw, sh).and_then(|p| p.scaled(w, h));
        }
        if let Some(dib) = cached {
            dib.draw(dc, x, y);
        }
    });
}

impl Cache {
    fn crystal(&mut self, pc: u32, edge: i32) -> Option<Surface> {
        if self.dragon.is_none() {
            self.dragon = Source::png(PET, 308, 308);
        }
        if self.gem.is_none() {
            self.gem = Source::png(GEMS, 924, 396);
        }
        let dragon = self.dragon.as_mut()?;
        let atlas = self.gem.as_ref()?;
        let level = pc.min(100) as usize;
        let l = level / 5;
        let r = if l == 16 { l } else { (l + 1).min(20) };
        let t = (level % 5) as u32;
        let cell = |value: usize| value % 7 * 132 + value / 7 * 132 * atlas.w;
        for j in 0..132 {
            for i in 0..132 {
                let k = j * atlas.w + i;
                let a = atlas.rgba[cell(l) + k];
                let b = atlas.rgba[cell(r) + k];
                let mix = |shift: u32| {
                    (((((a >> shift) & 255) * (5 - t) + ((b >> shift) & 255) * t) + 2) / 5) << shift
                };
                dragon.rgba[(j + 166) * 308 + i + 86] = mix(0) | mix(8) | mix(16) | mix(24);
            }
        }
        dragon.scaled(edge, edge)
    }
}
pub fn pet(dc: isize, x: i32, y: i32, edge: i32, mode: u32, phase: u32, pc: u32) {
    if dc == 0 || edge <= 0 {
        return;
    }
    CACHE.with(|s| {
        let Ok(mut c) = s.try_borrow_mut() else {
            return;
        };
        let angle = (phase % 12) as f32 * std::f32::consts::TAU / 12.;
        let (rise, sway) = match mode {
            1 => ((angle * 0.5).sin(), angle.sin()),
            2 => ((angle * 2.).sin() * 0.5 + 0.5, angle.sin() * 0.66),
            3 => (angle.sin().abs(), (angle * 2.).sin()),
            _ => (0., 0.),
        };
        let left = x + (sway * edge as f32 * 0.012).round() as i32;
        let top = y - (rise * edge as f32 * 0.026).round() as i32;
        if c.actor
            .as_ref()
            .is_none_or(|(n, s)| *n != pc || s.w != edge)
        {
            c.actor = c.crystal(pc, edge).map(|d| (pc, d));
        }
        if let Some((_, dib)) = &c.actor {
            dib.draw(dc, left, top);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_panel_and_live_gem() {
        for (name, w, h) in [
            ("hero", 674, 170),
            ("sky", 380, 164),
            ("receipt", 338, 110),
            ("pet", 44, 44),
        ] {
            let canvas = Surface::new(w, h).unwrap();
            blit(canvas.dc, name, 0, 0, w, h);
            unsafe {
                crate::win::GdiFlush();
                assert_ne!(*canvas.bits.add((h / 2 * w + w / 2) as usize) & 0xffffff, 0);
            }
        }
        let mut cache = Cache::default();
        let c = cache.crystal(60, 131).unwrap();
        let hot = cache.crystal(90, 131).unwrap();
        unsafe {
            assert_eq!(*c.bits, 0);
            let index = 110 * 131 + 65;
            let blue = *c.bits.add(index);
            let red = *hot.bits.add(index);
            assert!((blue & 255) > ((blue >> 16) & 255));
            assert!((red & 255) < ((red >> 16) & 255));
        }
        release();
    }
}
