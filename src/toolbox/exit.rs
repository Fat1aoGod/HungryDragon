//! Explicit, single-use tickets. Windows are requested to close; only the four
//! hidden component filenames under their expected product/version directories
//! ever qualify for a terminate handle. A service only receives SCM STOP.
use super::{wide, win, Row, H};
use crate::boost;
use std::{
    collections::{HashMap, HashSet},
    env,
    mem::{size_of, zeroed},
    path::Path,
    ptr::null,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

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
    p: [usize; 7],
    private_ws: usize,
    shared: u64,
}
#[repr(C)]
#[derive(Default)]
struct Io {
    reads: u64,
    writes: u64,
    other: u64,
    read_bytes: u64,
    write_bytes: u64,
    other_bytes: u64,
}
#[repr(C)]
#[derive(Default)]
struct Status {
    kind: u32,
    state: u32,
    accepted: u32,
    win32: u32,
    specific: u32,
    checkpoint: u32,
    wait: u32,
    pid: u32,
    flags: u32,
}
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> H;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> H;
    fn CloseHandle(h: H) -> i32;
    fn GetProcessTimes(p: H, start: *mut u64, end: *mut u64, k: *mut u64, u: *mut u64) -> i32;
    fn GetProcessIoCounters(p: H, io: *mut Io) -> i32;
    fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
    fn QueryFullProcessImageNameW(p: H, flags: u32, path: *mut u16, n: *mut u32) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> H;
    fn Process32FirstW(h: H, e: *mut Entry) -> i32;
    fn Process32NextW(h: H, e: *mut Entry) -> i32;
    fn WaitForSingleObject(h: H, timeout: u32) -> u32;
    fn TerminateProcess(p: H, exit: u32) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(process: H, access: u32, token: *mut H) -> i32;
    fn GetTokenInformation(
        token: H,
        class: u32,
        info: *mut usize,
        size: u32,
        used: *mut u32,
    ) -> i32;
    fn EqualSid(a: usize, b: usize) -> i32;
    fn OpenSCManagerW(host: *const u16, db: *const u16, access: u32) -> H;
    fn OpenServiceW(manager: H, name: *const u16, access: u32) -> H;
    fn CloseServiceHandle(s: H) -> i32;
    fn QueryServiceStatusEx(s: H, level: u32, st: *mut Status, size: u32, needed: *mut u32) -> i32;
    fn EnumDependentServicesW(
        s: H,
        active: u32,
        buf: *mut u8,
        len: u32,
        needed: *mut u32,
        count: *mut u32,
    ) -> i32;
    fn ControlService(s: H, command: u32, st: *mut Status) -> i32;
    fn RegOpenKeyExW(root: H, key: *const u16, options: u32, access: u32, out: *mut H) -> i32;
    fn RegEnumKeyExW(
        k: H,
        i: u32,
        name: *mut u16,
        n: *mut u32,
        r: *mut u32,
        c: *mut u16,
        s: *mut u32,
        t: *mut u64,
    ) -> i32;
    fn RegCloseKey(k: H) -> i32;
}
#[link(name = "psapi")]
extern "system" {
    fn GetProcessMemoryInfo(h: H, m: *mut Memory, n: u32) -> i32;
}
#[link(name = "user32")]
extern "system" {
    fn EnumWindows(callback: unsafe extern "system" fn(H, isize) -> i32, data: isize) -> i32;
    fn IsWindowVisible(w: H) -> i32;
    fn GetWindow(w: H, cmd: u32) -> H;
    fn IsWindowEnabled(w: H) -> i32;
}
struct Owned(H);
impl Owned {
    fn new(h: H) -> Option<Self> {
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
fn sid(p: H) -> Option<Box<[usize; 64]>> {
    let mut t = 0;
    if unsafe { OpenProcessToken(p, 8, &mut t) } == 0 {
        return None;
    }
    let token = Owned::new(t)?;
    let mut buf = Box::new([0usize; 64]);
    let mut n = 0;
    if unsafe {
        GetTokenInformation(
            token.0,
            1,
            buf.as_mut_ptr(),
            size_of::<[usize; 64]>() as u32,
            &mut n,
        )
    } == 0
        || buf[0] == 0
    {
        return None;
    }
    Some(buf)
}
fn session(pid: u32) -> Option<u32> {
    let mut s = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut s) } != 0 && s != 0).then_some(s)
}
fn process(pid: u32, component_action: bool) -> Option<Owned> {
    let me = std::process::id();
    if pid <= 4 || pid == me || session(pid)? != session(me)? {
        return None;
    }
    let p = Owned::new(unsafe { OpenProcess(0x101000 | u32::from(component_action), 0, pid) })?;
    let a = sid(p.0)?;
    let b = sid(unsafe { GetCurrentProcess() })?;
    if unsafe { EqualSid(a[0], b[0]) } == 0 || unsafe { WaitForSingleObject(p.0, 0) } != 258 {
        return None;
    }
    Some(p)
}
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Identity {
    pid: u32,
    path: String,
    born: u64,
}
fn times(p: H) -> Option<(u64, u64)> {
    let (mut b, mut e, mut k, mut u) = (0, 0, 0, 0);
    if unsafe { GetProcessTimes(p, &mut b, &mut e, &mut k, &mut u) } == 0 || e != 0 || b == 0 {
        return None;
    }
    Some((b, k + u))
}
fn identity(p: H, pid: u32) -> Option<Identity> {
    let mut buf = [0u16; 4096];
    let mut n = buf.len() as u32;
    if unsafe { QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n) } == 0 {
        return None;
    }
    let path = String::from_utf16(&buf[..n as usize])
        .ok()?
        .to_ascii_lowercase();
    Some(Identity {
        pid,
        path,
        born: times(p)?.0,
    })
}
fn mature(t: &Identity, sec: u64) -> bool {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        / 100
        + 116444736000000000;
    now.saturating_sub(t.born as u128) >= sec as u128 * 10000000
}
fn memory(p: H, private: bool) -> Option<u64> {
    let size = size_of::<Memory>() as u32;
    let mut m = Memory {
        size,
        private_ws: usize::MAX,
        ..Default::default()
    };
    if unsafe { GetProcessMemoryInfo(p, &mut m, size) } == 0 {
        return None;
    }
    if !private {
        Some(m.current as u64)
    } else if m.private_ws <= m.current {
        Some(m.private_ws as u64)
    } else {
        None
    }
}
fn quiet(p: H, t: &Identity, service: bool) -> bool {
    fn sample(p: H, born: u64) -> Option<(u64, Io)> {
        let mut io = Io::default();
        let (b, cpu) = times(p)?;
        (b == born && unsafe { GetProcessIoCounters(p, &mut io) } != 0).then_some((cpu, io))
    }
    let Some((c, a)) = sample(p, t.born) else {
        return false;
    };
    thread::sleep(Duration::from_millis(if service { 1100 } else { 740 }));
    let Some((d, b)) = sample(p, t.born) else {
        return false;
    };
    if d < c || d - c > 160000 || b.writes != a.writes || b.write_bytes != a.write_bytes {
        return false;
    }
    if service {
        b.reads == a.reads && b.other_bytes == a.other_bytes
    } else {
        b.read_bytes >= a.read_bytes
            && b.other_bytes >= a.other_bytes
            && (b.read_bytes - a.read_bytes).saturating_add(b.other_bytes - a.other_bytes) <= 16384
    }
}
type Tree = HashMap<u32, (u32, String)>;
fn tree() -> Option<Tree> {
    let h = Owned::new(unsafe { CreateToolhelp32Snapshot(2, 0) })?;
    let mut e: Entry = unsafe { zeroed() };
    e.size = size_of::<Entry>() as u32;
    if unsafe { Process32FirstW(h.0, &mut e) } == 0 {
        return None;
    }
    let mut out = Tree::new();
    loop {
        let n = e.file.iter().position(|&v| v == 0).unwrap_or(260);
        out.insert(
            e.pid,
            (
                e.parent,
                String::from_utf16_lossy(&e.file[..n]).to_ascii_lowercase(),
            ),
        );
        if unsafe { Process32NextW(h.0, &mut e) } == 0 {
            break;
        }
    }
    (unsafe { win::GetLastError() } == 18).then_some(out)
}
fn owner(w: H) -> u32 {
    let mut id = 0;
    if unsafe { win::GetWindowThreadProcessId(w, &mut id) } == 0 {
        0
    } else {
        id
    }
}
fn fg() -> u32 {
    owner(unsafe { win::GetForegroundWindow() })
}
struct Windows {
    visible: HashSet<u32>,
    mains: HashMap<u32, Vec<H>>,
}
fn windows() -> Option<Windows> {
    unsafe extern "system" fn visit(w: H, data: isize) -> i32 {
        if IsWindowVisible(w) != 0 {
            let pid = owner(w);
            if pid == 0 {
                return 0;
            }
            let s = &mut *(data as *mut Windows);
            s.visible.insert(pid);
            if GetWindow(w, 4) == 0 {
                s.mains.entry(pid).or_default().push(w);
            }
        }
        1
    }
    let mut s = Windows {
        visible: HashSet::new(),
        mains: HashMap::new(),
    };
    (unsafe { EnumWindows(visit, &mut s as *mut _ as isize) } != 0).then_some(s)
}
fn protected(pid: u32, preserve: u32) -> bool {
    let f = fg();
    f == 0 || pid == f || pid == preserve
}
fn hidden(id: u32, preserve: u32) -> bool {
    let Some(tree) = tree() else { return false };
    if tree.values().any(|(parent, _)| *parent == id) {
        return false;
    }
    let Some(w) = windows() else { return false };
    let mut pid = id;
    for _ in 0..64 {
        if protected(pid, preserve) || w.visible.contains(&pid) {
            return false;
        }
        let Some((par, _)) = tree.get(&pid) else {
            return false;
        };
        let Some((_, parent)) = tree.get(par) else {
            return true;
        };
        if *par <= 4
            || matches!(
                parent.as_str(),
                "explorer.exe"
                    | "services.exe"
                    | "svchost.exe"
                    | "sihost.exe"
                    | "winlogon.exe"
                    | "userinit.exe"
            )
        {
            return true;
        }
        pid = *par;
    }
    false
}
fn version(s: &str) -> bool {
    s.len() >= 3
        && s.split('.')
            .all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}
fn at_root(path: &str, relative: &str, local: bool) -> bool {
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .take(if local { 3 } else { 2 })
        .any(|var| {
            env::var(var).ok().is_some_and(|r| {
                !r.is_empty() && format!(r"{}\{}", r, relative).eq_ignore_ascii_case(path)
            })
        })
}
fn utility(path: &str) -> Option<&'static str> {
    let mut parts = path.rsplit('\\');
    let file = parts.next()?;
    let v = parts.next()?;
    if !version(v) {
        return None;
    }
    match file {
        "sogoucloud.exe" | "sgtool.exe"
            if at_root(path, &format!(r"SogouInput\{}\{}", v, file), true) =>
        {
            Some(if file == "sgtool.exe" {
                "搜狗 · 工具组件"
            } else {
                "搜狗 · 云组件"
            })
        }
        "wpsnotify.exe" | "wpsnotifyapp.exe"
            if at_root(path, &format!(r"Kingsoft\WPS Office\{}\{}", v, file), true) =>
        {
            Some("WPS · 消息提醒")
        }
        _ => None,
    }
}
fn helper(t: Identity, preserve: u32) -> Option<bool> {
    if utility(&t.path).is_none() || !mature(&t, 30) || !hidden(t.pid, preserve) {
        return None;
    }
    let p = process(t.pid, true)?;
    if identity(p.0, t.pid)? != t
        || !quiet(p.0, &t, false)
        || memory(p.0, true).is_none()
        || !hidden(t.pid, preserve)
        || unsafe { WaitForSingleObject(p.0, 0) } != 258
    {
        return None;
    }
    if unsafe { TerminateProcess(p.0, 0) } == 0 {
        return None;
    }
    Some(unsafe { WaitForSingleObject(p.0, 1200) } == 0)
}
pub(crate) enum Ticket {
    Helper(Identity),
    Normal(boost::Candidate),
    Service(String, Identity),
    Manual(Identity, H),
}
fn label(exe: &str) -> Option<&'static str> {
    Some(match exe.strip_suffix(".exe")? {
        "chrome" => "Chrome",
        "msedge" => "Microsoft Edge",
        "firefox" => "Firefox",
        "brave" => "Brave",
        "vivaldi" => "Vivaldi",
        "opera" => "Opera",
        "quark" => "夸克",
        "qq" => "QQ",
        "tim" => "TIM",
        "wechat" | "weixin" => "微信",
        "telegram" => "Telegram",
        "discord" => "Discord",
        "spotify" => "Spotify",
        "cloudmusic" => "网易云音乐",
        "qqmusic" => "QQ 音乐",
        "vlc" => "VLC",
        "potplayermini64" | "potplayermini" => "PotPlayer",
        "bilibili" => "哔哩哔哩",
        "steam" => "Steam",
        "wegame" => "WeGame",
        "epicgameslauncher" => "Epic Games 启动器",
        _ => return None,
    })
}
fn system(exe: &str) -> bool {
    const NAMES:&str="idle system registry csrss smss services lsass winlogon wininit svchost fontdrvhost dwm sihost explorer taskhostw tasklist taskmgr conhost ctfmon runtimebroker startmenuexperiencehost shellexperiencehost shellhost searchhost searchapp searchui searchindexer searchprotocolhost textinputhost inputapp lockapp dllhost spoolsv applicationframehost systemsettings sgrmbroker compattelrunner audiodg securityhealthsystray securityhealthservice systemsettingsbroker backgroundtaskhost smartscreen wudfhost useroobebroker winlogonui nvidia-smi nvcontainer nvdisplay.container igfxem igfxhk igfxtray taskhost wermgr werfault wmiprvse unsecapp rundll32";
    NAMES
        .split_whitespace()
        .any(|n| n == exe.strip_suffix(".exe").unwrap_or(exe))
}
fn manual(preserve: u32) -> Option<Vec<Row>> {
    let list = tree()?;
    let windows = windows()?;
    let focus = fg();
    let mut rows = Vec::new();
    let mut groups = HashMap::<&str, (u64, Vec<(u32, H)>, bool)>::new();
    let session_id = session(std::process::id())?;
    for (&pid, (_, exe)) in &list {
        if pid <= 4 || pid == std::process::id() || session(pid) != Some(session_id) || system(exe)
        {
            continue;
        }
        let g = groups.entry(exe).or_default();
        g.2 |= focus == 0 || focus == pid || preserve == pid;
        if let Some(ws) = windows.mains.get(&pid) {
            g.1.extend(ws.iter().map(|w| (pid, *w)));
        }
        if let Some(h) = Owned::new(unsafe { OpenProcess(0x1000, 0, pid) }) {
            g.0 = g.0.saturating_add(memory(h.0, false).unwrap_or(0));
        }
    }
    for (exe, (bytes, ws, active)) in groups {
        if bytes == 0 {
            continue;
        }
        let mut ticket = None;
        let status = if label(exe).is_none() {
            "仅查看"
        } else if active {
            "前台保护"
        } else if ws.len() > 1 {
            "多个窗口"
        } else if let Some(&(pid, w)) = ws.first() {
            let t = process(pid, false).and_then(|h| identity(h.0, pid));
            if let Some(t) = t.filter(|t| {
                t.path.rsplit('\\').next() == Some(exe)
                    && owner(w) == pid
                    && unsafe { IsWindowEnabled(w) } != 0
            }) {
                ticket = Some(Ticket::Manual(t, w));
                "可请求关闭"
            } else {
                "窗口受保护"
            }
        } else {
            "无可关闭窗口"
        };
        rows.push(Row::new(
            label(exe).unwrap_or(exe),
            status,
            "",
            bytes,
            ticket,
        ));
    }
    Some(rows)
}
fn request(t: Identity, w: H, preserve: u32) -> Option<bool> {
    let exe = t.path.rsplit('\\').next()?;
    label(exe)?;
    let h = process(t.pid, false)?;
    if identity(h.0, t.pid)? != t {
        return None;
    }
    let list = tree()?;
    let visible = windows()?;
    if !list.contains_key(&t.pid)
        || list.get(&fg())?.1 == exe
        || list.get(&preserve).is_some_and(|v| v.1 == exe)
    {
        return None;
    }
    let matching: Vec<_> = visible
        .mains
        .iter()
        .filter(|(id, _)| list.get(id).is_some_and(|v| v.1 == exe))
        .flat_map(|(_, w)| w.iter().copied())
        .collect();
    if matching != [w]
        || protected(t.pid, preserve)
        || owner(w) != t.pid
        || unsafe {
            IsWindowVisible(w) == 0 || IsWindowEnabled(w) == 0 || WaitForSingleObject(h.0, 0) != 258
        }
    {
        return None;
    }
    if unsafe { win::PostMessageW(w, 0x10, 0, 0) } == 0 {
        return None;
    }
    Some(unsafe { WaitForSingleObject(h.0, 1100) } == 0)
}
const PRINTER: &str = "alsckpospp";
fn quark(id: &str) -> Option<&str> {
    let v = id
        .strip_prefix("quarkupdaterservice")
        .or_else(|| id.strip_prefix("quarkupdaterinternalservice"))?;
    (version(v) && v.split('.').count() == 4 && v.split('.').all(|n| n.len() <= 5)).then_some(v)
}
fn path_ok(id: &str, path: &str) -> bool {
    let bytes = path.as_bytes();
    if bytes.len() < 4
        || bytes[1] != b':'
        || bytes[2] != b'\\'
        || path
            .split('\\')
            .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return false;
    }
    if id == PRINTER {
        return path.ends_with(r"\napos\alsckposprinterproxy.exe")
            && Path::new(path)
                .parent()
                .and_then(Path::parent)
                .is_some_and(|p| p.join("eleme-napos.exe").is_file());
    }
    quark(id).is_some_and(|v| {
        at_root(
            path,
            &format!(r"QuarkUpdater\QuarkUpdater\{}\updater.exe", v),
            false,
        )
    })
}
fn idle_service(id: &str, pid: u32) -> bool {
    tree().is_some_and(|t| {
        t.iter().all(|(&p, (par, exe))| {
            if p == pid {
                return true;
            }
            if *par == pid {
                return false;
            }
            if id == PRINTER {
                !matches!(exe.as_str(), "eleme-napos.exe" | "napos.exe")
            } else {
                !matches!(
                    exe.as_str(),
                    "updater.exe" | "quark.exe" | "quarkupdater.exe" | "quarksetup.exe"
                )
            }
        })
    })
}
struct Service(H);
impl Service {
    fn mgr() -> Option<Self> {
        let h = unsafe { OpenSCManagerW(null(), null(), 1) };
        if h == 0 {
            None
        } else {
            Some(Self(h))
        }
    }
    fn open(&self, id: &str, stop: bool) -> Option<Self> {
        if id != PRINTER && quark(id).is_none() {
            return None;
        }
        let h = unsafe { OpenServiceW(self.0, wide(id).as_ptr(), 12 | if stop { 32 } else { 0 }) };
        if h == 0 {
            None
        } else {
            Some(Self(h))
        }
    }
    fn state(&self) -> Option<Status> {
        let mut s = Status::default();
        let mut sz = 0;
        (unsafe { QueryServiceStatusEx(self.0, 0, &mut s, size_of::<Status>() as u32, &mut sz) }
            != 0)
            .then_some(s)
    }
    fn eligible(&self) -> Option<u32> {
        let s = self.state()?;
        let (mut need, mut count) = (0, 0);
        (s.acceptable()
            && unsafe {
                EnumDependentServicesW(self.0, 1, std::ptr::null_mut(), 0, &mut need, &mut count)
            } != 0
            && count == 0)
            .then_some(s.pid)
    }
}
impl Status {
    fn acceptable(&self) -> bool {
        self.kind & !0x100 == 0x10 && self.state == 4 && self.pid > 4 && self.accepted & 1 != 0
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}
fn services(out: &mut Vec<Row>) {
    let Some(mgr) = Service::mgr() else { return };
    let mut key = 0;
    if unsafe {
        RegOpenKeyExW(
            -2147483646,
            wide(r"SYSTEM\CurrentControlSet\Services").as_ptr(),
            0,
            8,
            &mut key,
        )
    } != 0
    {
        return;
    }
    for i in 0..100000 {
        let mut buf = [0u16; 256];
        let mut n = 256;
        if unsafe {
            RegEnumKeyExW(
                key,
                i,
                buf.as_mut_ptr(),
                &mut n,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        } != 0
        {
            break;
        }
        let id = String::from_utf16_lossy(&buf[..n as usize]).to_ascii_lowercase();
        let Some(service) = mgr.open(&id, false) else {
            continue;
        };
        let Some(pid) = service.eligible() else {
            continue;
        };
        let Some(p) = Owned::new(unsafe { OpenProcess(0x1000, 0, pid) }) else {
            continue;
        };
        let Some(t) = identity(p.0, pid) else {
            continue;
        };
        if !path_ok(&id, &t.path) || !idle_service(&id, pid) {
            continue;
        }
        let (name, note) = if id == PRINTER {
            (
                "淘宝闪购 · 打印服务",
                "停止后可能无法自动打印订单，接单期间请勿停用。",
            )
        } else {
            (
                if id.contains("internal") {
                    "夸克 · 内部更新服务"
                } else {
                    "夸克 · 更新服务"
                },
                "可能推迟夸克更新，仅在没有更新活动时尝试停止。",
            )
        };
        out.push(Row::new(
            name,
            "停止服务",
            note,
            memory(p.0, true).unwrap_or(0),
            Some(Ticket::Service(id, t)),
        ));
    }
    unsafe {
        RegCloseKey(key);
    }
}
fn stop(id: String, t: Identity, preserve: u32) -> Option<bool> {
    let service = Service::mgr()?.open(&id, true)?;
    if !mature(&t, 15)
        || service.eligible()? != t.pid
        || protected(t.pid, preserve)
        || !path_ok(&id, &t.path)
        || !idle_service(&id, t.pid)
    {
        return None;
    }
    let p = Owned::new(unsafe { OpenProcess(0x1000, 0, t.pid) })?;
    if identity(p.0, t.pid)? != t
        || !quiet(p.0, &t, true)
        || !idle_service(&id, t.pid)
        || protected(t.pid, preserve)
        || service.eligible()? != t.pid
    {
        return None;
    }
    if unsafe { ControlService(service.0, 1, &mut Status::default()) } == 0 {
        return None;
    }
    for _ in 0..20 {
        let Some(s) = service.state() else { break };
        if s.state == 1 {
            return Some(true);
        }
        if s.pid != t.pid || s.state != 3 {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    Some(false)
}
fn optional(preserve: u32) -> Vec<Row> {
    let mut rows = Vec::new();
    if let Some(list) = tree() {
        for (pid, (_, exe)) in list {
            if !matches!(
                exe.as_str(),
                "sogoucloud.exe" | "sgtool.exe" | "wpsnotify.exe" | "wpsnotifyapp.exe"
            ) {
                continue;
            }
            let Some(h) = process(pid, false) else {
                continue;
            };
            let Some(t) = identity(h.0, pid) else {
                continue;
            };
            let Some(name) = utility(&t.path) else {
                continue;
            };
            if !mature(&t, 30) || !hidden(pid, preserve) {
                continue;
            }
            let note = if name.starts_with("搜狗") {
                "可能暂停云候选或工具栏，输入法可能重新启动此组件。"
            } else {
                "暂停本次 WPS 消息提醒。"
            };
            rows.push(Row::new(
                name,
                "结束组件",
                note,
                memory(h.0, true).unwrap_or(0),
                Some(Ticket::Helper(t)),
            ));
        }
    }
    for c in boost::scan_mode(preserve, boost::Mode::Normal)
        .into_iter()
        .filter(|a| a.can_close)
    {
        let name = c.name.clone();
        rows.push(Row::new(
            &name,
            "请求退出",
            "请求正常关闭最小化窗口，请先保存工作。",
            c.mib << 20,
            Some(Ticket::Normal(c)),
        ));
    }
    services(&mut rows);
    rows
}
pub(crate) fn scan(page: usize, preserve: u32) -> Vec<Row> {
    let mut rows = if page == 0 {
        optional(preserve)
    } else {
        manual(preserve).unwrap_or_default()
    };
    rows.sort_by_key(|r| std::cmp::Reverse(r.bytes));
    rows
}
pub(crate) fn apply(ticket: Ticket, preserve: u32) -> Option<bool> {
    match ticket {
        Ticket::Manual(t, w) => request(t, w, preserve),
        Ticket::Normal(c) => boost::exit_chosen(c, preserve),
        Ticket::Service(id, t) => stop(id, t, preserve),
        Ticket::Helper(t) => helper(t, preserve),
    }
}
#[cfg(test)]
pub(super) fn dummy_ticket() -> Ticket {
    Ticket::Manual(
        Identity {
            pid: 0,
            path: String::new(),
            born: 0,
        },
        0,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_paths() {
        let root = env::var("ProgramFiles").unwrap().to_ascii_lowercase();
        let img = format!(r"{}\sogouinput\16.6.0.1\sgtool.exe", root);
        assert!(utility(&img).is_some());
        for altered in [
            img.replace("sgtool", "sogouinput"),
            img.replace("sogouinput", "other"),
            img.replace("16.6.0.1", "..."),
            img + ".bak",
        ] {
            assert!(utility(&altered).is_none())
        }
        let p = format!(r"{}\quarkupdater\quarkupdater\1.0.0.23\updater.exe", root);
        assert!(path_ok("quarkupdaterservice1.0.0.23", &p));
        assert!(!path_ok("quarkupdaterservice1.0.0.24", &p));
        assert!(!path_ok("quarkupdaterservice1.0.0.23", &(p + ".bak")));
        assert!(quark("quarkupdaterinternalservice1.0.0.23").is_some());
        for id in [
            "quarkupdaterservice1.0.0.23_x",
            "quarkupdaterservice1.0.0.234567",
            "windefend",
            "steam client service",
            "clash_verge_service",
        ] {
            assert!(quark(id).is_none())
        }
    }
    #[test]
    fn never_shared() {
        let mut s = Status {
            kind: 0x110,
            state: 4,
            accepted: 1,
            pid: 123,
            ..Default::default()
        };
        assert!(s.acceptable());
        s.kind = 0x20;
        assert!(!s.acceptable());
        s.kind = 0x10;
        s.accepted = 0;
        assert!(!s.acceptable());
        assert!(label("explorer.exe").is_none() && label("node.exe").is_none());
        assert_eq!(label("steam.exe"), Some("Steam"));
    }
}
