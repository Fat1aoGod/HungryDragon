//! Working-set relief for Windows. Inventory uses query-only handles. A scan
//! ticket identifies a specific process instance, never just an executable name.
use std::{
    collections::{HashMap, HashSet},
    mem::{size_of, zeroed},
    os::windows::process::CommandExt,
    process::{self, Command},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[path = "boost/actions.rs"]
mod actions;
#[path = "boost/adaptive.rs"]
mod adaptive;
#[path = "boost/game.rs"]
mod game;
pub use adaptive::{auto_epoch, cancel_auto, monitor, record_manual};
#[path = "boost/icons.rs"]
mod icons;
#[path = "boost/inventory.rs"]
mod inventory;
#[path = "boost/panel.rs"]
mod panel;
pub use icons::paint_icon;
pub use panel::{group_panel, panel_scan};
#[path = "boost/policy.rs"]
mod policy;
#[path = "boost/system.rs"]
mod system;
pub use actions::{exit_chosen, review, run, whole};
pub use inventory::scan_mode;
pub use system::available_mib;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Normal,
    Game,
    Strong,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub badge: String,
    pub category: String,
    pub view_only: bool,
    pub icon_path: String,
    pub key: String,
    pub default_on: bool,
    pub can_close: bool,
    pub held: usize,
    pub name: String,
    pub mib: u64,
    pub count: usize,
    tickets: Vec<Ticket>,
    close: Option<(u32, Handle)>,
    priority: bool,
    mode: Mode,
    consumed: Arc<AtomicBool>,
    members: Vec<u32>,
}
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct Ticket {
    pid: u32,
    birth: u64,
    path: String,
}
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub closed: usize,
    pub pending: usize,
    pub whole: bool,
    pub before_mib: i64,
    pub after_mib: i64,
    pub detail: String,
    pub message: String,
    pub delay_ms: u64,
    follow: Vec<(String, Ticket, u64, u64)>,
    pub trimmed: usize,
    pub skipped: usize,
    pub saved_mib: i64,
}

const MIB: u64 = 1 << 20;
const WAIT_TIMEOUT: u32 = 258;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const SYNCHRONIZE: u32 = 0x100000;
const PROCESS_SET_QUOTA: u32 = 0x100;
type Handle = isize;
#[repr(C)]
struct Entry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    file: [u16; 260],
}
#[repr(C)]
#[derive(Default)]
struct Memory {
    size: u32,
    faults: u32,
    peak: usize,
    current: usize,
    other: [usize; 7],
    private_ws: usize,
    shared_commit: u64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Io {
    reads: u64,
    writes: u64,
    other: u64,
    read_bytes: u64,
    write_bytes: u64,
    other_bytes: u64,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[repr(C)]
#[derive(Default)]
struct Monitor {
    size: u32,
    display: Rect,
    work: Rect,
    flags: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> Handle;
    fn GetLastError() -> u32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn CloseHandle(h: Handle) -> i32;
    fn GetProcessTimes(h: Handle, start: *mut u64, end: *mut u64, k: *mut u64, u: *mut u64) -> i32;
    fn GetProcessIoCounters(h: Handle, counters: *mut Io) -> i32;
    fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
    fn QueryFullProcessImageNameW(h: Handle, flags: u32, path: *mut u16, n: *mut u32) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(h: Handle, p: *mut Entry) -> i32;
    fn Process32NextW(h: Handle, p: *mut Entry) -> i32;
    fn WaitForSingleObject(h: Handle, timeout: u32) -> u32;
    fn CreateEventW(
        sec: *const std::ffi::c_void,
        manual: i32,
        state: i32,
        name: *const u16,
    ) -> Handle;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> Handle;
    fn SetEvent(h: Handle) -> i32;
    fn GetDriveTypeW(path: *const u16) -> u32;
}
#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
    fn GetTokenInformation(
        token: Handle,
        class: u32,
        info: *mut usize,
        size: u32,
        used: *mut u32,
    ) -> i32;
    fn EqualSid(a: usize, b: usize) -> i32;
}
#[link(name = "psapi")]
extern "system" {
    fn GetProcessMemoryInfo(h: Handle, m: *mut Memory, n: u32) -> i32;
    fn EmptyWorkingSet(h: Handle) -> i32;
}
#[link(name = "user32")]
extern "system" {
    fn EnumWindows(callback: unsafe extern "system" fn(Handle, isize) -> i32, data: isize) -> i32;
    fn GetForegroundWindow() -> Handle;
    fn GetWindowThreadProcessId(w: Handle, pid: *mut u32) -> u32;
    fn IsWindowVisible(w: Handle) -> i32;
    fn IsIconic(w: Handle) -> i32;
    fn GetClassNameW(w: Handle, text: *mut u16, n: i32) -> i32;
    fn GetWindowLongW(w: Handle, index: i32) -> i32;
    fn GetWindow(w: Handle, cmd: u32) -> Handle;
    fn IsWindowEnabled(w: Handle) -> i32;
    fn PostMessageW(w: Handle, msg: u32, wp: usize, lp: isize) -> i32;
    fn GetWindowRect(w: Handle, rect: *mut Rect) -> i32;
    fn MonitorFromWindow(w: Handle, flags: u32) -> Handle;
    fn GetMonitorInfoW(m: Handle, out: *mut Monitor) -> i32;
}
#[link(name = "dwmapi")]
extern "system" {
    fn DwmGetWindowAttribute(w: Handle, attr: u32, out: *mut i32, len: u32) -> i32;
}

struct Owned(Handle);
impl Owned {
    fn checked(h: Handle) -> Option<Self> {
        if h == 0 || h == -1 {
            None
        } else {
            Some(Self(h))
        }
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn user(h: Handle) -> Option<Box<[usize; 64]>> {
    let mut token = 0;
    if unsafe { OpenProcessToken(h, 8, &mut token) } == 0 {
        return None;
    }
    let token = Owned::checked(token)?;
    // TOKEN_USER has a SID pointer into the returned buffer. Keep its address stable.
    let mut buf = Box::new([0usize; 64]);
    let mut used = 0;
    if unsafe {
        GetTokenInformation(
            token.0,
            1,
            buf.as_mut_ptr(),
            size_of::<[usize; 64]>() as u32,
            &mut used,
        )
    } == 0
        || buf[0] == 0
    {
        return None;
    }
    Some(buf)
}
fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0 && id != 0).then_some(id)
}
fn image(h: Handle) -> Option<String> {
    let mut buf = [0u16; 2048];
    let mut n = buf.len() as u32;
    if unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) } == 0 {
        return None;
    }
    String::from_utf16(&buf[..n as usize])
        .ok()
        .map(|s| s.to_ascii_lowercase())
}
fn times(h: Handle) -> Option<(u64, u64)> {
    let (mut born, mut died, mut k, mut u) = (0, 0, 0, 0);
    if unsafe { GetProcessTimes(h, &mut born, &mut died, &mut k, &mut u) } == 0
        || died != 0
        || born == 0
    {
        return None;
    }
    Some((born, k + u))
}
fn resident(h: Handle) -> Option<u64> {
    footprint(h).map(|(bytes, _)| bytes)
}
fn footprint(h: Handle) -> Option<(u64, u32)> {
    let size = size_of::<Memory>() as u32;
    let mut m = Memory {
        size,
        private_ws: usize::MAX,
        ..Default::default()
    };
    if unsafe { GetProcessMemoryInfo(h, &mut m, size) } == 0 || m.private_ws > m.current {
        return None;
    }
    Some((m.private_ws as u64, m.faults))
}
struct Context {
    sid: Box<[usize; 64]>,
    session: u32,
}
impl Context {
    fn new() -> Option<Self> {
        Some(Self {
            sid: user(unsafe { GetCurrentProcess() })?,
            session: session(process::id())?,
        })
    }
    fn open(&self, pid: u32, act: bool) -> Option<Owned> {
        if pid <= 4 || pid == process::id() || session(pid)? != self.session {
            return None;
        }
        let access = PROCESS_QUERY_LIMITED_INFORMATION
            | SYNCHRONIZE
            | if act { PROCESS_SET_QUOTA } else { 0 };
        let p = Owned::checked(unsafe { OpenProcess(access, 0, pid) })?;
        let sid = user(p.0)?;
        if session(pid)? != self.session
            || unsafe { EqualSid(sid[0], self.sid[0]) } == 0
            || unsafe { WaitForSingleObject(p.0, 0) } != WAIT_TIMEOUT
        {
            return None;
        }
        Some(p)
    }
}

struct Process {
    parent: u32,
    exe: String,
}
type Tree = HashMap<u32, Process>;
fn processes() -> Option<Tree> {
    let h = Owned::checked(unsafe { CreateToolhelp32Snapshot(2, 0) })?;
    let mut e: Entry = unsafe { zeroed() };
    e.size = size_of::<Entry>() as u32;
    let mut tree = Tree::new();
    if unsafe { Process32FirstW(h.0, &mut e) } == 0 {
        return None;
    }
    loop {
        let len = e.file.iter().position(|c| *c == 0).unwrap_or(e.file.len());
        let mut exe = String::from_utf16_lossy(&e.file[..len]);
        exe.make_ascii_lowercase();
        tree.insert(
            e.pid,
            Process {
                parent: e.parent,
                exe,
            },
        );
        if unsafe { Process32NextW(h.0, &mut e) } == 0 {
            break;
        }
    }
    (unsafe { GetLastError() } == 18).then_some(tree)
}
fn parent(tree: &Tree, id: u32) -> Option<u32> {
    let up = tree.get(&id)?.parent;
    let p = tree.get(&up)?;
    if id == up
        || up <= 4
        || matches!(
            p.exe.as_str(),
            "explorer.exe"
                | "winlogon.exe"
                | "sihost.exe"
                | "svchost.exe"
                | "services.exe"
                | "userinit.exe"
        )
    {
        None
    } else {
        Some(up)
    }
}
fn ancestors(tree: &Tree, id: u32) -> impl Iterator<Item = u32> + '_ {
    std::iter::successors(Some(id), move |p| parent(tree, *p)).take(64)
}
fn foreground() -> Option<u32> {
    let mut pid = 0;
    let ok = unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    (ok != 0 && pid != 0).then_some(pid)
}
fn full(rect: Rect, m: Rect) -> bool {
    m.right > m.left
        && m.bottom > m.top
        && rect.left <= m.left + 4
        && rect.top <= m.top + 4
        && rect.right >= m.right - 4
        && rect.bottom >= m.bottom - 4
}
#[derive(Default)]
struct Scene {
    active: HashSet<u32>,
    apps: HashSet<u32>,
    framed: HashSet<u32>,
    visible: HashSet<u32>,
    windows: HashSet<u32>,
    minimized: Vec<(u32, Handle)>,
}
unsafe extern "system" fn collect(w: Handle, data: isize) -> i32 {
    let scene = &mut *(data as *mut Scene);
    let mut id = 0;
    if IsWindowVisible(w) == 0 || GetWindowThreadProcessId(w, &mut id) == 0 || id == 0 {
        return 1;
    }
    let ext = GetWindowLongW(w, -20);
    scene.windows.insert(id);
    let frame = GetWindowLongW(w, -16) & 0xc80000 == 0xc80000;
    if GetWindow(w, 4) == 0
        && ext & 0x08000080 == 0
        && (frame || ext & 0x40000 != 0 || IsIconic(w) != 0)
    {
        scene.apps.insert(id);
        if frame {
            scene.framed.insert(id);
        }
    }
    if IsIconic(w) != 0 {
        scene.minimized.push((id, w));
        return 1;
    }
    let mut cloaked = 0;
    if DwmGetWindowAttribute(w, 14, &mut cloaked, 4) == 0 && cloaked != 0 {
        return 1;
    }
    scene.visible.insert(id);
    let mut rect = Rect::default();
    let mut screen = Monitor {
        size: size_of::<Monitor>() as u32,
        ..Default::default()
    };
    let mut class = [0u16; 96];
    let n = GetClassNameW(w, class.as_mut_ptr(), 96);
    if GetWindowRect(w, &mut rect) == 0
        || n <= 0
        || GetMonitorInfoW(MonitorFromWindow(w, 2), &mut screen) == 0
        || full(rect, screen.display)
        || (ext & 8 != 0 && rect.right - rect.left > 63 && rect.bottom - rect.top > 63)
        || any(
            &String::from_utf16_lossy(&class[..n as usize]).to_ascii_lowercase(),
            &[
                "unitywnd",
                "unrealwindow",
                "glfw",
                "sdl_app",
                "valve001",
                "grcwindow",
                "godot",
            ],
        )
    {
        scene.active.insert(id);
    }
    1
}
impl Scene {
    fn get(preserve: u32) -> Option<Self> {
        let mut scene = Self::default();
        if unsafe { EnumWindows(collect, &mut scene as *mut Self as isize) } == 0 {
            return None;
        }
        scene.active.insert(foreground()?);
        if preserve != 0 {
            scene.active.insert(preserve);
        }
        Some(scene)
    }
    fn blocks(&self, tree: &Tree, pid: u32) -> bool {
        // No climb back down from an ancestor. In particular, Explorer must
        // never turn every application it launched into a foreground app.
        ancestors(tree, pid).any(|p| self.active.contains(&p))
            || self
                .active
                .iter()
                .any(|id| ancestors(tree, *id).any(|p| p == pid))
    }
}
fn any(s: &str, parts: &[&str]) -> bool {
    parts.iter().any(|part| s.contains(part))
}
#[cfg(test)]
fn label(tree: &Tree, pid: u32, path: &str, _window: bool) -> Option<String> {
    if path.rsplit('\\').next()? != tree.get(&pid)?.exe {
        return None;
    }
    policy::component(tree, pid, path).map(|r| r.name)
}

static COOLDOWN: OnceLock<Mutex<HashMap<(u32, u64), Instant>>> = OnceLock::new();
fn held(pid: u32, born: u64) -> bool {
    let Some(c) = COOLDOWN.get() else {
        return false;
    };
    let Ok(mut c) = c.lock() else { return true };
    c.retain(|_, t| t.elapsed() < Duration::from_secs(180));
    c.contains_key(&(pid, born))
}
#[allow(dead_code)]
pub fn scan(preserve: u32) -> Vec<Candidate> {
    scan_mode(preserve, Mode::Strong)
}

struct Sample {
    cpu: u64,
    io: Io,
    at: Instant,
}
impl Sample {
    fn read(h: Handle, born: u64) -> Option<Self> {
        let (t, cpu) = times(h)?;
        let mut io = Io::default();
        if t != born || unsafe { GetProcessIoCounters(h, &mut io) } == 0 {
            return None;
        }
        Some(Self {
            cpu,
            io,
            at: Instant::now(),
        })
    }
    fn quiet(&self, next: &Self, priority: bool) -> bool {
        let sec = next.at.saturating_duration_since(self.at).as_secs_f64();
        let below = |a: u64, b: u64, rate: u64| b >= a && (b - a) as f64 <= rate as f64 * sec;
        (0.35..=6.0).contains(&sec)
            && below(
                self.cpu,
                next.cpu,
                if priority { 3_800_000 } else { 2_500_000 },
            )
            && below(self.io.read_bytes, next.io.read_bytes, 8 * MIB)
            && below(
                self.io.other_bytes,
                next.io.other_bytes,
                if priority { 12 * MIB } else { 6 * MIB },
            )
            && below(self.io.write_bytes, next.io.write_bytes, MIB)
            && below(self.io.writes, next.io.writes, 2048)
    }
}
fn trim(h: Handle, birth: u64, start: &Sample, priority: bool) -> Option<u64> {
    let after = Sample::read(h, birth)?;
    if !start.quiet(&after, priority) {
        return None;
    }
    let bytes = resident(h)?;
    if bytes < 2 * MIB
        || unsafe { WaitForSingleObject(h, 0) } != WAIT_TIMEOUT
        || unsafe { EmptyWorkingSet(h) } == 0
    {
        return None;
    }
    Some(bytes)
}
#[allow(dead_code)]
pub fn reclaim(items: &[Candidate], preserve: u32) -> Report {
    run(items, preserve, Mode::Strong, |_| {})
}

// The fixture never scans for candidates. Only the private child returned by
// Command::spawn can be trimmed here, even if other copies are already running.
fn event(name: &str, make: bool) -> Option<Owned> {
    let name = name.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let h = unsafe {
        if make {
            CreateEventW(std::ptr::null(), 1, 0, name.as_ptr())
        } else {
            OpenEventW(SYNCHRONIZE | 2, 0, name.as_ptr())
        }
    };
    Owned::checked(h)
}
pub fn fixture_child() {
    let Ok(token) = std::env::var("DRAGON_RUST_FIXTURE") else {
        return;
    };
    let (Some(ready), Some(check)) = (event(&token, false), event(&(token + "-check"), false))
    else {
        process::exit(3)
    };
    let mut bytes = vec![0u8; 48 * MIB as usize];
    for (i, p) in bytes.chunks_exact_mut(4096).enumerate() {
        p[0] = (i % 251 + 1) as u8;
    }
    std::hint::black_box(&bytes);
    if unsafe { SetEvent(ready.0) } == 0 || unsafe { WaitForSingleObject(check.0, 12000) } != 0 {
        process::exit(4);
    }
    if bytes
        .chunks_exact(4096)
        .enumerate()
        .any(|(i, p)| p[0] != (i % 251 + 1) as u8)
    {
        process::exit(5);
    }
}
pub fn fixture() -> Result<String, String> {
    use std::os::windows::io::AsRawHandle;
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let token = format!("Local\\DragonFixture-{}-{suffix}", process::id());
    let ready = event(&token, true).ok_or("ready event")?;
    let check = event(&format!("{token}-check"), true).ok_or("check event")?;
    let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .arg("--fixture-child")
        .env("DRAGON_RUST_FIXTURE", token)
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|e| e.to_string())?;
    let test = || -> Result<u64, String> {
        if unsafe { WaitForSingleObject(ready.0, 7000) } != 0 {
            return Err("child not ready".into());
        }
        let birth = times(child.as_raw_handle() as Handle)
            .ok_or("child birth")?
            .0;
        let ctx = Context::new().ok_or("test context")?;
        let h = ctx
            .open(child.id(), true)
            .ok_or("child owner or quota access")?;
        let start = Sample::read(h.0, birth).ok_or("sample")?;
        thread::sleep(Duration::from_millis(710));
        let before = trim(h.0, birth, &start, false).ok_or("trim")?;
        thread::sleep(Duration::from_millis(100));
        let after = resident(h.0).ok_or("recheck")?;
        if before < after + 32 * MIB {
            return Err(format!("sample drop too small: {before} -> {after} bytes"));
        }
        Ok((before - after) / MIB)
    };
    let result = test();
    unsafe {
        SetEvent(check.0);
    }
    if unsafe { WaitForSingleObject(child.as_raw_handle() as Handle, 4000) } != 0 {
        return Err("child timeout".into());
    }
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("child page verification failed".into());
    }
    Ok(format!(
        "PASS isolated child: {} MiB reclaimed, 12288 pages verified",
        result?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Tree {
        [
            (100, 0, "explorer.exe"),
            (101, 100, "chatgpt.exe"),
            (102, 101, "cmd.exe"),
            (103, 102, "node.exe"),
            (104, 100, "wegame.exe"),
            (105, 104, "browser.exe"),
            (106, 100, "clash-verge.exe"),
            (107, 106, "msedgewebview2.exe"),
            (108, 100, "360tray.exe"),
            (109, 108, "node.exe"),
            (110, 100, "powershell.exe"),
        ]
        .into_iter()
        .map(|(id, parent, exe)| {
            (
                id,
                Process {
                    parent,
                    exe: exe.into(),
                },
            )
        })
        .collect()
    }
    #[test]
    fn foreground_tree_both_directions_without_explorer_fanout() {
        let tree = sample();
        let mut scene = Scene::default();
        scene.active.extend([100, 101]);
        assert!(scene.blocks(&tree, 103));
        assert!(!scene.blocks(&tree, 104));
        assert!(!scene.blocks(&tree, 107));
        scene.active = HashSet::from([103]);
        assert!(scene.blocks(&tree, 101));
        let mut cyclic = sample();
        cyclic.get_mut(&101).unwrap().parent = 103;
        assert!(!scene.blocks(&cyclic, 104));
    }
    #[test]
    fn fullscreen_across_displays() {
        let monitor = Rect {
            left: -2560,
            top: 90,
            right: 0,
            bottom: 1530,
        };
        assert!(full(monitor, monitor));
        assert!(full(
            Rect {
                left: -2558,
                right: -2,
                ..monitor
            },
            monitor
        ));
        assert!(!full(
            Rect {
                bottom: 1480,
                ..monitor
            },
            monitor
        ));
    }
    #[test]
    fn owners_and_exclusions() {
        let tree = sample();
        let node = r"c:\app\codex\node.exe";
        assert_eq!(
            label(&tree, 103, node, false).as_deref(),
            Some("Codex · Node")
        );
        assert_eq!(
            label(&tree, 105, r"c:\app\wegame\qbblinktrial\browser.exe", false).as_deref(),
            Some("WeGame · 网页组件")
        );
        assert_eq!(
            label(
                &tree,
                107,
                r"c:\app\microsoft\edgewebview\application\120\msedgewebview2.exe",
                false
            )
            .as_deref(),
            Some("Clash · WebView2")
        );
        assert!(label(&tree, 109, node, false).is_none());
        assert!(label(&tree, 103, r"c:\steamapps\common\game\node.exe", false).is_none());
        assert!(label(&tree, 110, r"c:\windows\system32\powershell.exe", true).is_none());
        assert!(label(&tree, 106, r"c:\app\clash-verge.exe", true).is_none());
        assert!(label(&tree, 103, r"c:\app\different.exe", false).is_none());
    }
    #[test]
    fn busy_and_short_samples_are_skipped() {
        let start = Sample {
            cpu: 100,
            io: Io::default(),
            at: Instant::now(),
        };
        let mut next = Sample {
            cpu: 101,
            io: Io::default(),
            at: start.at + Duration::from_secs(1),
        };
        assert!(start.quiet(&next, false));
        next.cpu = 3_000_000;
        assert!(!start.quiet(&next, false));
        assert!(start.quiet(&next, true));
        next.io.write_bytes = 2 * MIB;
        assert!(!start.quiet(&next, true));
        next.cpu = 102;
        next.io.write_bytes = 0;
        next.at = start.at + Duration::from_millis(5);
        assert!(!start.quiet(&next, true));
    }
    #[test]
    fn windows_native_layout() {
        assert_eq!(size_of::<Memory>(), 96);
        assert_eq!(size_of::<Entry>(), 568);
        assert_eq!(size_of::<Monitor>(), 40);
        assert_eq!(size_of::<Io>(), 48);
    }
}
