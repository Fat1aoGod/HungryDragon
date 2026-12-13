//! Sample physical adapters and, only on demand, the system NVIDIA driver.
//! All driver calls are made off the tray thread. Release the library when idle.
use crate::win::{wide, H};
use std::{
    collections::HashMap,
    ptr::null_mut,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
#[derive(Default, Clone)]
pub struct Reading {
    pub cpu: String,
    pub gpu: String,
    pub load: Option<u32>,
    pub vram: String,
    pub temp: String,
    pub nic: String,
    pub down: String,
    pub up: String,
    pub speed: (f64, f64),
}
impl Reading {
    pub fn cpu_detail(&self) -> String {
        let t = unsafe { GetTickCount64() } / 60000;
        format!(
            "{} 个逻辑处理器  ·  已运行 {} 天 {} 小时 {} 分",
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1),
            t / 1440,
            (t / 60) % 24,
            t % 60
        )
    }
    pub fn pct(&self) -> String {
        self.load
            .map(|n| format!("{n}%"))
            .unwrap_or_else(|| "—".into())
    }
    pub fn info(&self, ram: &crate::win::Memory, cpu: u32) -> String {
        format!("好能吃的大肥龙   ·   {}\r\n{}     {cpu}%\r\n{}\r\n内存 {}%   已用 {:.1} / {:.1} GB\r\n{}    {}   {}   {}\r\n下载 {}    上传 {}",crate::traffic::stamp(),self.cpu,self.cpu_detail(),ram.load,ram.total.saturating_sub(ram.free)as f64/1073741824.,ram.total as f64/1073741824.,self.gpu,self.pct(),self.vram,self.temp,self.down,self.up)
    }
}
#[repr(C)]
struct Nic {
    luid: u64,
    index: u32,
    id: [u8; 16],
    alias: [u16; 257],
    description: [u16; 257],
    address_len: u32,
    addr: [u8; 64],
    mtu: u32,
    kind: u32,
    attributes: [u32; 5],
    flags: u8,
    status: u32,
    admin: u32,
    connection: u32,
    network: [u8; 16],
    ctype: u32,
    tx_speed: u64,
    rx_speed: u64,
    rx: u64,
    in_counts: [u64; 8],
    tx: u64,
    out_counts: [u64; 8],
}
const _: () = assert!(
    std::mem::size_of::<Nic>() == 1352
        && std::mem::offset_of!(Nic, rx) == 1208
        && std::mem::offset_of!(Nic, tx) == 1280
);
#[link(name = "iphlpapi")]
extern "system" {
    fn GetIfTable2(p: *mut *mut u8) -> u32;
    fn FreeMibTable(p: *mut u8);
}
#[link(name = "kernel32")]
extern "system" {
    fn GetTickCount64() -> u64;
    fn LoadLibraryExW(name: *const u16, file: H, flags: u32) -> H;
    fn GetProcAddress(h: H, name: *const u8) -> usize;
    fn FreeLibrary(h: H) -> i32;
}
fn rate(mut n: f64) -> String {
    let mut k = 0;
    while n >= 1024. && k < 3 {
        k += 1;
        n /= 1024.
    }
    format!("{n:.1} {}", ["B/s", "KB/s", "MB/s", "GB/s"][k])
}
#[derive(Default)]
struct Network {
    prev: HashMap<u64, (u64, u64)>,
    at: Option<Instant>,
}
impl Network {
    fn read(&mut self, r: &mut Reading) {
        let mut data = null_mut();
        if unsafe { GetIfTable2(&mut data) } != 0 || data.is_null() {
            self.prev.clear();
            return;
        }
        let n = unsafe { data.cast::<u32>().read() };
        let now = Instant::now();
        let elapsed = self
            .at
            .replace(now)
            .map(|x| x.elapsed().as_secs_f64())
            .unwrap_or(0.);
        let (mut down, mut up, mut measured) = (0., 0., false);
        let mut next = HashMap::new();
        let mut names = vec![];
        let string = |w: &[u16]| {
            String::from_utf16_lossy(&w[..w.iter().position(|&k| k == 0).unwrap_or(w.len())])
        };
        for i in 0..n as usize {
            let nic = unsafe { &*data.add(8).cast::<Nic>().add(i) };
            if nic.status != 1
                || nic.flags & 3 != 1
                || !matches!(nic.kind, 6 | 71)
                || next.contains_key(&nic.luid)
            {
                continue;
            }
            let a = string(&nic.alias);
            let d = string(&nic.description);
            let key = format!("{a} {d}").to_ascii_lowercase();
            if key.contains("radmin") || key.contains("famatech") {
                continue;
            }
            names.push(if a.is_empty() { d } else { a });
            next.insert(nic.luid, (nic.rx, nic.tx));
            if let Some(&(x, y)) = self.prev.get(&nic.luid) {
                if elapsed > 0. && elapsed < 90. && nic.rx >= x && nic.tx >= y {
                    down += (nic.rx - x) as f64 / elapsed;
                    up += (nic.tx - y) as f64 / elapsed;
                    measured = true
                }
            }
        }
        unsafe {
            FreeMibTable(data);
        }
        self.prev = next;
        r.nic = names.join(" + ");
        if measured {
            r.speed = (down, up);
            r.down = rate(down);
            r.up = rate(up)
        }
    }
}
type Init = unsafe extern "C" fn() -> i32;
type First = unsafe extern "C" fn(u32, *mut H) -> i32;
type Name = unsafe extern "C" fn(H, *mut u8, u32) -> i32;
type Values = unsafe extern "C" fn(H, *mut u32) -> i32;
type Temp = unsafe extern "C" fn(H, u32, *mut u32) -> i32;
type Memory = unsafe extern "C" fn(H, *mut u64) -> i32;
struct Driver {
    h: H,
    device: H,
    name: String,
    release: Option<Init>,
    load: Option<Values>,
    temperature: Option<Temp>,
    memory: Option<Memory>,
}
impl Drop for Driver {
    fn drop(&mut self) {
        unsafe {
            if let Some(f) = self.release {
                f();
            }
            FreeLibrary(self.h);
        }
    }
}
impl Driver {
    fn open() -> Option<Self> {
        unsafe {
            let h = LoadLibraryExW(wide("nvml.dll").as_ptr(), 0, 0x800);
            if h == 0 {
                return None;
            }
            let mut d = Self {
                h,
                device: 0,
                name: String::new(),
                release: None,
                load: None,
                temperature: None,
                memory: None,
            };
            macro_rules! f {
                ($n:literal,$t:ty) => {{
                    let p = GetProcAddress(h, concat!($n, "\0").as_ptr());
                    if p == 0 {
                        None
                    } else {
                        Some(std::mem::transmute::<usize, $t>(p))
                    }
                }};
            }
            let init = f!("nvmlInit_v2", Init)?;
            let shutdown = f!("nvmlShutdown", Init)?;
            if init() != 0 {
                return None;
            }
            d.release = Some(shutdown);
            if f!("nvmlDeviceGetHandleByIndex_v2", First)?(0, &mut d.device) != 0 || d.device == 0 {
                return None;
            }
            let mut text = [0u8; 128];
            if f!("nvmlDeviceGetName", Name)?(d.device, text.as_mut_ptr(), 128) == 0 {
                d.name = String::from_utf8_lossy(&text).trim_end_matches('\0').into();
            }
            d.load = f!("nvmlDeviceGetUtilizationRates", Values);
            d.temperature = f!("nvmlDeviceGetTemperature", Temp);
            d.memory = f!("nvmlDeviceGetMemoryInfo", Memory);
            Some(d)
        }
    }
    fn read(&self, r: &mut Reading) {
        unsafe {
            r.gpu = self.name.clone();
            let mut p = [0; 2];
            let mut c = 0;
            let mut m = [0; 3];
            if self
                .load
                .is_some_and(|f| f(self.device, p.as_mut_ptr()) == 0)
                && p[0] <= 100
            {
                r.load = Some(p[0])
            }
            if self
                .temperature
                .is_some_and(|f| f(self.device, 0, &mut c) == 0)
                && c <= 150
            {
                r.temp = format!("{c} °C")
            }
            if self
                .memory
                .is_some_and(|f| f(self.device, m.as_mut_ptr()) == 0)
                && m[0] > 0
                && m[2] <= m[0]
            {
                r.vram = format!(
                    "显存 {:.1} / {:.1} GB",
                    m[2] as f64 / 1073741824.,
                    m[0] as f64 / 1073741824.
                )
            }
        }
    }
}
pub fn start() -> (mpsc::SyncSender<bool>, mpsc::Receiver<Reading>) {
    let (tx, rx) = mpsc::sync_channel(1);
    let (out, input) = mpsc::channel();
    thread::spawn(move || {
        let mut net = Network::default();
        let mut gpu = None;
        let mut retry = Instant::now();
        let mut last = retry;
        let cpu = crate::prefs::string(
            0x80000002u32 as i32 as isize,
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "ProcessorNameString",
        )
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace(" CPU", "")
        .split('@')
        .next()
        .unwrap_or("")
        .trim()
        .to_owned();
        while let Ok(want) = rx.recv() {
            let mut r = Reading {
                cpu: cpu.clone(),
                down: "—".into(),
                up: "—".into(),
                ..Reading::default()
            };
            net.read(&mut r);
            if want {
                last = Instant::now();
                if gpu.is_none() && last >= retry {
                    gpu = Driver::open();
                    if gpu.is_none() {
                        retry = last + Duration::from_secs(60)
                    }
                }
                if let Some(g) = &gpu {
                    g.read(&mut r);
                    if r.load.is_none() && r.vram.is_empty() {
                        gpu = None;
                        retry = last + Duration::from_secs(60);
                    }
                }
            } else if last.elapsed().as_secs() > 12 {
                gpu = None;
            }
            if out.send(r).is_err() {
                break;
            }
        }
    });
    (tx, input)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_metrics() {
        let (tx, rx) = start();
        for _ in 0..2 {
            tx.send(true).unwrap();
            let r = rx.recv_timeout(Duration::from_secs(10)).unwrap();
            assert!(!r.cpu.is_empty());
            println!(
                "CPU available, GPU={} VRAM={} network={}",
                r.load.is_some(),
                !r.vram.is_empty(),
                !r.nic.is_empty()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
pub fn system_usage() -> Option<u32> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            root: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    let s = std::env::var("SystemDrive").ok()? + "\\";
    let (mut a, mut t, mut f) = (0, 0, 0);
    if unsafe { GetDiskFreeSpaceExW(wide(&s).as_ptr(), &mut a, &mut t, &mut f) } == 0 || t == 0 {
        return None;
    }
    Some((100. * (1. - f as f64 / t as f64)).round().clamp(0., 100.) as u32)
}
