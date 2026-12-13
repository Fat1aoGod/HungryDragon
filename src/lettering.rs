//! Draw labels in physical pixels with DirectWrite. One software DC target per
//! UI thread, no GPU surface. Windows without this path keep the GDI fallback.
use crate::win::{wide, Rect, H};
use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::c_void,
    ptr::{null, null_mut},
};
type P = *mut c_void;
#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
const D2D: Guid = Guid(
    0x06152247,
    0x6f50,
    0x465a,
    [0x92, 0x45, 0x11, 0x8b, 0xfd, 0x3b, 0x60, 0x07],
);
const WRITE: Guid = Guid(
    0xb859ee5a,
    0xd838,
    0x4b5b,
    [0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48],
);
#[link(name = "d2d1")]
extern "system" {
    fn D2D1CreateFactory(kind: u32, id: &Guid, flags: *const u32, out: *mut P) -> i32;
}
#[link(name = "dwrite")]
extern "system" {
    fn DWriteCreateFactory(kind: u32, id: &Guid, out: *mut P) -> i32;
}

// The interface slots follow the system headers d2d1.h and dwrite.h.
// All COM references stay on their owner thread.
struct Com(P);
macro_rules! invoke {
    ($obj:expr,$idx:literal,($($arg:ty),*) -> $ret:ty $(,$v:expr)*) => {{
        let ptr=$obj.0;
        let method:unsafe extern "system" fn(P,$($arg),*)->$ret=std::mem::transmute(*(*(ptr as *const *const P)).add($idx));
        method(ptr,$($v),*)
    }}
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            invoke!(self,2,()->u32);
        }
    }
}
fn create(f: impl FnOnce(*mut P) -> i32) -> Option<Com> {
    let mut ptr = null_mut();
    if f(&mut ptr) < 0 || ptr.is_null() {
        None
    } else {
        Some(Com(ptr))
    }
}
type Key = (u8, i32, i32);
struct Text {
    brush: Com,
    target: Com,
    formats: HashMap<Key, Com>,
    write: Com,
    _factory: Com,
}
impl Text {
    unsafe fn new() -> Option<Self> {
        let factory = create(|out| D2D1CreateFactory(0, &D2D, null(), out))?;
        let write = create(|out| DWriteCreateFactory(0, &WRITE, out))?;
        // Software, BGRA8, ignore alpha, 96 dpi, no special usage or feature level.
        let props = [1u32, 87, 3, 96f32.to_bits(), 96f32.to_bits(), 0, 0];
        let target = create(|out| invoke!(factory,16,(*const u32,*mut P)->i32,props.as_ptr(),out))?;
        let brush = create(
            |out| invoke!(target,8,(*const f32,P,*mut P)->i32,[1f32;4].as_ptr(),null_mut(),out),
        )?;
        invoke!(target,34,(u32)->(),2); // grayscale, including on non-RGB displays
        Some(Self {
            brush,
            target,
            formats: HashMap::new(),
            write,
            _factory: factory,
        })
    }
    unsafe fn format(&mut self, key: Key) -> Option<&Com> {
        if !self.formats.contains_key(&key) {
            let (face, size, weight) = key;
            let family = wide(match face {
                1 => "Segoe MDL2 Assets",
                2 => "Segoe UI",
                _ => "Microsoft YaHei UI",
            });
            let fmt = create(|out| {
                invoke!(self.write,15,(*const u16,P,i32,u32,u32,f32,*const u16,*mut P)->i32,
            family.as_ptr(),null_mut(),weight,0,5,size as f32,wide("zh-cn").as_ptr(),out)
            })?;
            if invoke!(fmt,4,(u32)->i32,2) < 0 || invoke!(fmt,5,(u32)->i32,1) < 0 {
                return None;
            }
            let mark = create(|out| invoke!(self.write,20,(P,*mut P)->i32,fmt.0,out))?;
            if invoke!(fmt,9,(*const u32,P)->i32,[1u32,0,0].as_ptr(),mark.0) < 0 {
                return None;
            }
            if self.formats.len() >= 96 {
                self.formats.clear();
            }
            self.formats.insert(key, fmt);
        }
        self.formats.get(&key)
    }
    unsafe fn draw(
        &mut self,
        dc: H,
        r: Rect,
        s: &str,
        size: i32,
        weight: i32,
        color: u32,
        align: u32,
    ) -> bool {
        let face = if s.starts_with(|ch: char| ('\u{e000}'..='\u{f8ff}').contains(&ch)) {
            1
        } else if s.is_ascii() {
            2
        } else {
            0
        };
        let weight = if face == 1 {
            400
        } else if weight >= 600 && face == 0 && size <= 13 {
            400
        } else {
            weight
        };
        let Some(f) = self.format((face, size, weight)) else {
            return false;
        };
        if invoke!(f,3,(u32)->i32,match align {1=>2,2=>1,_=>0}) < 0 {
            return false;
        }
        let format = f.0;
        let c = |s: u32| ((color >> s) & 255) as f32 / 255.;
        let rgba = [c(16), c(8), c(0), 1.0];
        let layout = [0., 0., (r.r - r.l) as f32, (r.b - r.t) as f32];
        let text = wide(s);
        if invoke!(self.target,57,(H,*const Rect)->i32,dc,&r) < 0 {
            return false;
        }
        invoke!(self.brush,8,(*const f32)->(),rgba.as_ptr());
        invoke!(self.target,48,()->());
        invoke!(self.target,27,(*const u16,u32,P,*const f32,P,u32,u32)->(),text.as_ptr(),(text.len()-1)as u32,format,layout.as_ptr(),self.brush.0,2,0);
        invoke!(self.target,49,(*mut u64,*mut u64)->i32,null_mut(),null_mut()) >= 0
    }
}
thread_local! {static ENGINE:RefCell<Option<Text>>=const {RefCell::new(None)};}
pub fn paint(dc: H, r: Rect, s: &str, size: i32, weight: i32, color: u32, align: u32) -> bool {
    if s.is_empty() || r.l >= r.r || r.t >= r.b {
        return true;
    }
    ENGINE.with(|e| {
        let Ok(mut x) = e.try_borrow_mut() else {
            return false;
        };
        if x.is_none() {
            *x = unsafe { Text::new() };
        }
        x.as_mut()
            .is_some_and(|font| unsafe { font.draw(dc, r, s, size, weight, color, align) })
    })
}
pub fn release() {
    ENGINE.with(|e| {
        if let Ok(mut x) = e.try_borrow_mut() {
            *x = None;
        }
    });
}
