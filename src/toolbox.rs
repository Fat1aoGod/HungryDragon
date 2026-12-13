//! Win32 tools are created on first use, off the notification-area thread.
//! All user choices refer to the original scan only. A selection is never
//! persisted, and navigations invalidate outstanding scan responses.
pub(crate) mod exit;
mod network;
mod ui;
use crate::win::{self, wide, H};
use std::{
    cell::RefCell,
    mem::zeroed,
    ptr::null,
    sync::{
        atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering::SeqCst},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub const SHOW_PANEL: u32 = 0x83a0;
pub const RECYCLE_STRONG: u32 = 0x83a1;
const DISPLAY: u32 = 0x83a2;
const WAKE: u32 = 0x83a3;
const FINISH: u32 = 0x83a4;
static MAIN: AtomicIsize = AtomicIsize::new(0);
static HANDLE: AtomicIsize = AtomicIsize::new(0);
static STARTING: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static BOOST: AtomicBool = AtomicBool::new(false);
static SAVED: AtomicU32 = AtomicU32::new(0);
static TARGET: AtomicUsize = AtomicUsize::new(0);
static PERIOD: AtomicUsize = AtomicUsize::new(0);
static PREVIOUS: AtomicU32 = AtomicU32::new(0);

pub fn init(hwnd: H) {
    MAIN.store(hwnd, SeqCst);
}
pub fn busy() -> bool {
    BUSY.load(SeqCst)
}
pub fn set_boosting(on: bool) {
    BOOST.store(on, SeqCst);
}
pub fn preserve(pid: u32) {
    SAVED.store(pid, SeqCst);
}
pub fn shutdown() {
    MAIN.store(0, SeqCst);
    let h = HANDLE.load(SeqCst);
    if h != 0 {
        post(h, FINISH);
    }
}
pub fn visible() -> bool {
    let h = HANDLE.load(SeqCst);
    h != 0 && unsafe { IsWindowVisible(h) != 0 && IsIconic(h) == 0 }
}
#[allow(dead_code)]
pub fn active() -> bool {
    visible()
}
pub fn net_link(proxy: bool) {
    system(MAIN.load(SeqCst), 8 + usize::from(proxy));
}
pub fn open_nodes(period: usize) {
    PERIOD.store(period.min(2), SeqCst);
    open(6);
}
pub fn open(page: usize) {
    let p = SAVED.swap(0, SeqCst);
    PREVIOUS.store(if p > 0 { p } else { win::foreground() }, SeqCst);
    TARGET.store(page.min(6), SeqCst);
    let h = HANDLE.load(SeqCst);
    if h != 0 {
        post(h, DISPLAY);
        return;
    }
    if !STARTING.swap(true, SeqCst) {
        let result = thread::Builder::new().name("工具箱".into()).spawn(|| {
            unsafe {
                run();
            }
            HANDLE.store(0, SeqCst);
            STARTING.store(false, SeqCst);
        });
        if result.is_err() {
            STARTING.store(false, SeqCst);
        }
    }
}
fn post(h: H, msg: u32) -> bool {
    h != 0 && unsafe { win::PostMessageW(h, msg, 0, 0) } != 0
}
fn emit(h: H, tx: &mpsc::Sender<Event>, e: Event) {
    if tx.send(e).is_ok() {
        post(h, WAKE);
    }
}

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(w: H, text: *const u16, title: *const u16, style: u32) -> i32;
    fn AdjustWindowRectEx(rc: *mut win::Rect, style: u32, menu: i32, ex: u32) -> i32;
    fn IsIconic(w: H) -> i32;
    fn IsWindowVisible(w: H) -> i32;
    fn GetWindowRect(w: H, r: *mut win::Rect) -> i32;
    fn SetCapture(w: H) -> H;
    fn ReleaseCapture() -> i32;
    fn DestroyWindow(w: H) -> i32;
    fn OpenClipboard(w: H) -> i32;
    fn EmptyClipboard() -> i32;
    fn CloseClipboard() -> i32;
    fn SetClipboardData(format: u32, data: H) -> H;
    fn TrackMouseEvent(e: *mut Track) -> i32;
}
#[repr(C)]
struct Track {
    size: u32,
    flags: u32,
    hwnd: H,
    delay: u32,
}
#[link(name = "kernel32")]
extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> H;
    fn GlobalLock(h: H) -> *mut u16;
    fn GlobalUnlock(h: H) -> i32;
    fn GlobalFree(h: H) -> H;
    fn GetSystemDirectoryW(s: *mut u16, n: u32) -> u32;
}
#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        w: H,
        verb: *const u16,
        path: *const u16,
        params: *const u16,
        dir: *const u16,
        show: i32,
    ) -> H;
}
fn copy(h: H, text: &str) -> bool {
    unsafe {
        let data = wide(text);
        let mem = GlobalAlloc(2, data.len() * 2);
        if mem == 0 {
            return false;
        }
        let p = GlobalLock(mem);
        if p.is_null() {
            GlobalFree(mem);
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        GlobalUnlock(mem);
        if OpenClipboard(h) == 0 {
            GlobalFree(mem);
            return false;
        }
        let ok = EmptyClipboard() != 0 && SetClipboardData(13, mem) != 0;
        CloseClipboard();
        if !ok {
            GlobalFree(mem);
        }
        ok
    }
}
fn dialog(h: H, title: &str, message: &str, confirm: bool) -> bool {
    unsafe {
        MessageBoxW(
            h,
            wide(message).as_ptr(),
            wide(title).as_ptr(),
            if confirm { 0x134 } else { 0x40 },
        ) == 6
    }
}
const TOOLS: [(&str, &str, &str, &str, &str); 10] = [
    (
        "创建还原点",
        "查看系统保护，手动创建还原点。",
        "\u{e823}",
        "SystemPropertiesProtection.exe",
        "",
    ),
    (
        "系统还原",
        "打开向导，查看可回退的时间点。",
        "\u{e777}",
        "rstrui.exe",
        "",
    ),
    (
        "可靠性历史",
        "按时间查看应用崩溃、更新和报错。",
        "\u{e9d9}",
        "perfmon.exe",
        "/rel",
    ),
    (
        "开机启动项",
        "选择哪些应用能在登录后自动打开。",
        "\u{e7b5}",
        "ms-settings:startupapps",
        "",
    ),
    (
        "任务管理器",
        "查看进程、开机影响和 GPU 负载。",
        "\u{e9d2}",
        "taskmgr.exe",
        "",
    ),
    (
        "磁盘清理",
        "选择磁盘和想要清理的文件。",
        "\u{e74d}",
        "cleanmgr.exe",
        "",
    ),
    (
        "应用与功能",
        "查找、修改或卸载应用程序。",
        "\u{e71d}",
        "ms-settings:appsfeatures",
        "",
    ),
    (
        "Windows 安全中心",
        "查看系统防护状态和隔离记录。",
        "\u{ea18}",
        "windowsdefender:",
        "",
    ),
    ("网络连接", "", "", "control.exe", "ncpa.cpl"),
    ("代理设置", "", "", "ms-settings:network-proxy", ""),
];
fn system(h: H, i: usize) {
    let Some(&(_, _, _, file, args)) = TOOLS.get(i) else {
        return;
    };
    unsafe {
        let mut dir = [0u16; 512];
        let n = GetSystemDirectoryW(dir.as_mut_ptr(), 512) as usize;
        if n == 0 || n >= 512 {
            return;
        }
        let path = if file.ends_with(".exe") {
            format!("{}\\{}", String::from_utf16_lossy(&dir[..n]), file)
        } else {
            file.into()
        };
        if ShellExecuteW(
            h,
            wide("open").as_ptr(),
            wide(&path).as_ptr(),
            wide(args).as_ptr(),
            dir.as_ptr(),
            1,
        ) <= 32
        {
            dialog(
                h,
                "系统工具",
                "Windows 未能打开此工具，请检查系统组件或权限。",
                false,
            );
        }
    }
}

pub(crate) struct Row {
    pub name: String,
    pub kind: &'static str,
    pub note: &'static str,
    pub bytes: u64,
    pub ticket: Option<exit::Ticket>,
    pub checked: bool,
}
impl Row {
    fn new(
        name: &str,
        kind: &'static str,
        note: &'static str,
        bytes: u64,
        ticket: Option<exit::Ticket>,
    ) -> Self {
        Self {
            name: name.to_owned(),
            kind,
            note,
            bytes,
            ticket,
            checked: false,
        }
    }
}
enum Event {
    Inventory(u64, Vec<Row>),
    Step(String),
    Finished(String, String, bool),
    Net(usize, network::Check),
    Network(String),
    Flushed(bool),
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Action {
    Minimize,
    Hide,
    Toggle(usize),
    Slider,
    Scroll,
    OverviewBoost,
    Reset,
    Quit,
    Period(usize),
    Bytes(usize, usize),
    Tab(usize),
    Panel,
    Refresh,
    Details,
    Tick(usize),

    Submit(bool),
    System(usize),
    Start,
    Flush,
    Copy,
}
#[derive(Default)]
struct Selection {
    rows: Vec<Row>,
    top: usize,
    epoch: u64,
}
impl Selection {
    fn reset(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.rows.clear();
        self.top = 0;
    }
    fn receive(&mut self, id: u64, rows: Vec<Row>) {
        if id == self.epoch {
            self.rows = rows;
        }
    }
    fn choose(&mut self, index: usize) {
        if let Some(r) = self.rows.get_mut(index) {
            if r.ticket.is_some() {
                r.checked = !r.checked;
            }
        }
    }
    fn selected(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| r.checked && r.ticket.is_some())
    }
}
struct State {
    hwnd: H,
    dpi: i32,

    page: usize,
    preserve: u32,
    model: Selection,
    loading: bool,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    status: String,
    details: String,
    network: [Option<network::Check>; 5],
    network_status: String,
    testing: bool,
    hover: Option<Action>,
    press: Option<Action>,
    tracking: bool,
    lock_until: Instant,
    prefs: crate::prefs::Prefs,
    readings: crate::metrics::Reading,
    cpu: u32,
    ram: win::Memory,
    history: [Vec<u32>; 2],
    traffic: crate::traffic::View,
    period: usize,
    toast: Option<(Instant, String)>,
    last_tick: Option<Instant>,
}
impl State {
    fn new(hwnd: H, dpi: i32, _art: H) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            hwnd,
            dpi,

            page: 0,
            preserve: 0,
            model: Selection::default(),
            loading: false,
            tx,
            rx,
            status: String::new(),
            details: String::new(),
            network: Default::default(),
            network_status: String::new(),
            testing: false,
            hover: None,
            press: None,
            tracking: false,
            lock_until: Instant::now(),
            prefs: Default::default(),
            readings: Default::default(),
            cpu: 0,
            ram: Default::default(),
            history: Default::default(),
            traffic: Default::default(),
            period: 0,
            toast: None,
            last_tick: None,
        }
    }
    fn invalidate(&self) {
        unsafe {
            win::InvalidateRect(self.hwnd, null(), 0);
        }
    }
    fn forget(&mut self) {
        if matches!(self.press, Some(Action::Slider | Action::Scroll)) {
            unsafe {
                ReleaseCapture();
            }
        }
        self.model.reset();
        self.press = None;
        self.hover = None;
        self.loading = false;
    }
    fn hide(&mut self) {
        self.forget();
        crate::lettering::release();
        unsafe {
            win::KillTimer(self.hwnd, 1);
            win::ShowWindow(self.hwnd, 0);
        }
    }
    fn show_meter(&mut self) {
        unsafe {
            win::SetTimer(self.hwnd, 1, 1000, 0);
        }
        self.tick();
        self.invalidate();
    }
    fn tick(&mut self) {
        let (mut preferences, readings, cpu, ram) = crate::shared::get();
        if self.press == Some(Action::Slider) {
            preferences.opt.opacity = self.prefs.opt.opacity;
        }
        let mut changed =
            self.prefs.opt != preferences.opt || self.prefs.startup != preferences.startup;
        self.prefs = preferences;
        self.readings = readings;
        self.cpu = cpu;
        self.ram = ram;
        if self
            .last_tick
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(850))
        {
            if self.last_tick.is_some_and(|t| t.elapsed().as_secs() >= 4) {
                for v in &mut self.history {
                    v.clear()
                }
            }
            self.last_tick = Some(Instant::now());
            for (i, cur) in [Some(cpu), self.readings.load].into_iter().enumerate() {
                if let Some(n) = cur {
                    let v = &mut self.history[i];
                    v.push(n.min(100));
                    if v.len() > 40 {
                        v.remove(0);
                    }
                }
            }
        }
        if self.page == 6 {
            self.traffic = crate::traffic::view(self.period);
            self.model.top = self
                .model
                .top
                .min(self.traffic.rows.len().saturating_sub(ui::count(self.page)));
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|(t, _)| t.elapsed().as_secs() >= 3)
        {
            self.toast = None;
            changed = true;
        }
        if changed || matches!(self.page, 4 | 6) {
            self.invalidate();
        }
    }
    fn load(&mut self) {
        self.forget();
        if self.page > 1 || busy() {
            return;
        }
        self.loading = true;
        let (id, h, p, prev, tx) = (
            self.model.epoch,
            self.hwnd,
            self.page,
            self.preserve,
            self.tx.clone(),
        );
        thread::spawn(move || emit(h, &tx, Event::Inventory(id, exit::scan(p, prev))));
    }
    fn switch(&mut self, p: usize) {
        self.page = p;
        self.load();
        self.tick();
        self.invalidate();
    }
    fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Event::Inventory(id, rows) => {
                    if self.model.epoch == id {
                        self.loading = false;
                        self.model.receive(id, rows);
                    }
                }
                Event::Step(s) => self.status = s,
                Event::Finished(s, details, recover) => {
                    self.status = s;
                    self.details = details;
                    self.lock_until = Instant::now() + Duration::from_secs(12);
                    BUSY.store(false, SeqCst);
                    if recover && !post(MAIN.load(SeqCst), RECYCLE_STRONG) {
                        self.status.push_str(" · 未启动回收");
                    }
                    if unsafe { IsWindowVisible(self.hwnd) != 0 && IsIconic(self.hwnd) == 0 } {
                        self.load();
                    }
                }
                Event::Net(index, check) => self.network[index] = Some(check),
                Event::Network(s) => {
                    self.testing = false;
                    self.network_status = s;
                }
                Event::Flushed(ok) => {
                    self.testing = false;
                    self.network = Default::default();
                    self.network_status = if ok {
                        "已清理 DNS 缓存，可以重新检查。"
                    } else {
                        "系统未允许清理 DNS 缓存。请检查权限。"
                    }
                    .into();
                }
            }
        }
        self.invalidate();
    }
    fn exit_selected(&mut self, strong: bool) {
        let n = self.model.selected().count();
        if n == 0 || busy() || self.page > 1 {
            return;
        }
        if BOOST.load(SeqCst) || self.lock_until > Instant::now() {
            self.status = if BOOST.load(SeqCst) {
                "加速正在进行中，请稍后再试。".into()
            } else {
                format!(
                    "请在 {} 秒后重试。",
                    self.lock_until
                        .saturating_duration_since(Instant::now())
                        .as_secs()
                        + 1
                )
            };
            return;
        }
        if BUSY.swap(true, SeqCst) {
            return;
        }
        if BOOST.load(SeqCst) {
            BUSY.store(false, SeqCst);
            return;
        }
        let mut message = format!("确认处理已选的 {n} 项？请先保存工作。\n\n");
        for r in self.model.selected() {
            message.push_str(&format!("{}　{}\n", r.kind, r.name));
        }
        if self.model.selected().any(|r| r.kind == "结束组件") {
            message.push_str("\n「结束组件」会直接结束无窗口的空闲组件。")
        }
        if self.model.selected().any(|r| r.kind == "停止服务") {
            message.push_str("\n仅停止本次服务，保留原启动设置。")
        }
        if strong {
            message.push_str("\n随后按强力档的勾选回收内存。")
        }
        if !dialog(self.hwnd, "好能吃的大肥龙 · 确认操作", &message, true)
            || unsafe { IsIconic(self.hwnd) != 0 || IsWindowVisible(self.hwnd) == 0 }
        {
            BUSY.store(false, SeqCst);
            return;
        }
        let items: Vec<_> = self
            .model
            .rows
            .drain(..)
            .filter(|r| r.checked)
            .filter_map(|r| Some((r.name, r.kind, r.ticket?)))
            .collect();
        self.forget();
        self.status = "正在复核应用状态…".into();
        let (h, tx, prev) = (self.hwnd, self.tx.clone(), self.preserve);
        thread::spawn(move || {
            let (mut ok, mut pending, mut skipped) = (0, 0, 0);
            let mut log = String::new();
            for (name, kind, ticket) in items {
                emit(h, &tx, Event::Step(format!("{kind} · {name}")));
                let result = match exit::apply(ticket, prev) {
                    Some(true) => {
                        ok += 1;
                        if kind == "停止服务" {
                            "已停止，保留原启动设置"
                        } else {
                            "已退出"
                        }
                    }
                    Some(false) => {
                        pending += 1;
                        "已请求，未确认退出"
                    }
                    None => {
                        skipped += 1;
                        "正在使用、已变化或权限不足，跳过"
                    }
                };
                log.push_str(&format!("{name}   {result}\n"));
            }
            let summary =
                format!("已退出或停止 {ok} 项  ·  待确认 {pending} 项  ·  跳过 {skipped} 项");
            if strong {
                log.push_str("\n强力回收的结果请查看托盘小报告。")
            }
            emit(
                h,
                &tx,
                Event::Finished(summary.clone(), format!("{summary}\n\n{log}"), strong),
            )
        });
    }
    fn limit(&self) -> usize {
        (if self.page == 6 {
            self.traffic.rows.len()
        } else {
            self.model.rows.len()
        })
        .saturating_sub(ui::count(self.page))
    }
    fn scroll(&mut self, amount: i32) {
        self.model.top = (self.model.top as i32 + amount).max(0) as usize;
        self.model.top = self.model.top.min(self.limit());
        self.hover = None;
        self.press = None;
        self.invalidate();
    }
    fn drag(&mut self, x: i32, y: i32) {
        match self.press {
            Some(Action::Slider) => {
                let value = 45 + ((x - 508).clamp(0, 284) * 11 + 142) / 284 * 5;
                if self.prefs.opt.opacity != value {
                    self.prefs.opt.opacity = value;
                    crate::shared::update(self.prefs.opt);
                    self.invalidate();
                }
            }
            Some(Action::Scroll) => {
                let (top, height) = ui::track(self.page);
                let n = ui::count(self.page);
                let limit = self.limit();
                let thumb = (height * n as i32 / (n + limit).max(1) as i32).max(20);
                let rail = (height - thumb).max(1);
                self.model.top = (((y - top - thumb / 2).clamp(0, rail) as usize * limit)
                    + (rail / 2) as usize)
                    / rail as usize;
                self.invalidate();
            }
            _ => (),
        }
    }
    fn toggle(&mut self, index: usize) {
        let mut o = crate::shared::get().0.opt;
        match index {
            0 => {
                crate::shared::startup();
                self.prefs.startup = !self.prefs.startup;
                return;
            }
            1 => {
                o.dragon = !o.dragon;
                o.x = i32::MIN;
                o.y = i32::MIN;
                o.orb = true;
            }
            2 => o.speed = !o.speed,
            3 => o.snap = !o.snap,
            4 => o.hide_full = !o.hide_full,
            5 => o.orb = !o.orb,
            6 => {
                o.x = i32::MIN;
                o.y = i32::MIN;
                o.orb = true;
            }
            _ => return,
        }
        self.prefs.opt = o;
        crate::shared::update(o);
    }
    fn action(&mut self, a: Action) {
        match a{
            Action::Minimize=>{self.forget();unsafe{win::KillTimer(self.hwnd,1);win::ShowWindow(self.hwnd,6);}},
            Action::Hide=>self.hide(),
            Action::OverviewBoost=>crate::shared::boost(),
            Action::Toggle(i)=>self.toggle(i),
            Action::Reset=>self.toggle(6),
            Action::Quit=>crate::shared::quit(),
            Action::Period(i)=>{self.period=i;PERIOD.store(i,SeqCst);self.model.top=0;self.tick();}
            Action::Tab(k)=>self.switch(k),
            Action::Panel=>{self.hide();post(MAIN.load(SeqCst),SHOW_PANEL);}
            Action::Refresh=>if !busy()&&!self.loading{self.status.clear();self.load();},
            Action::Details=>if !self.details.is_empty(){dialog(self.hwnd,"上次关闭明细",&self.details,false);},
            Action::Tick(i)=>self.model.choose(i),

            Action::Submit(recover)=>self.exit_selected(recover),
            Action::System(i)=>system(self.hwnd,i),
            Action::Start if !self.testing=>{
                self.network=Default::default();self.testing=true;self.network_status="正在检查本机连接、网关和微软网站…".into();
                let(h,tx)=(self.hwnd,self.tx.clone());
                thread::spawn(move||{
                    let text=network::run(|i,r|emit(h,&tx,Event::Net(i,r)));emit(h,&tx,Event::Network(text))
                });
            }
            Action::Flush if !self.testing&&dialog(self.hwnd,"清理 DNS 缓存","清除 Windows 临时保存的域名解析结果？不会修改网络、代理或 DNS 服务器设置。",true)=>{
                self.testing=true;self.network_status="正在清理缓存…".into();
                let(h,tx)=(self.hwnd,self.tx.clone());thread::spawn(move||emit(h,&tx,Event::Flushed(network::flush())));
            }
            Action::Copy=>{
                let mut text=self.readings.info(&self.ram,self.cpu);
                text.push_str("\r\n");
                for (title,check) in ui::CHECKS.iter().zip(&self.network){
                    if let Some(r)=check{text.push_str(&format!("{title}   {}   {}\r\n",r.text,r.note));}
                }
                if !text.is_empty(){
                    text.push_str(&self.network_status);
                    self.toast=Some((Instant::now(),if copy(self.hwnd,&text){"已复制到剪贴板，可以直接贴给 AI。"}else{"暂时无法访问剪贴板，请重试。"}.into()));
                }
            }
            _=>()
        }
        self.invalidate();
    }
}
thread_local! { static STATE:RefCell<Option<State>>=const{RefCell::new(None)}; }
unsafe extern "system" fn window(h: H, msg: u32, wp: usize, lp: isize) -> isize {
    if msg == 2 || msg == FINISH {
        win::PostQuitMessage(0);
        return 0;
    }
    // Non-client messages can synchronously call us again (caption drag,
    // close and minimize). Let those messages run outside the state borrow.
    if !matches!(
        msg,
        DISPLAY | WAKE | 0x10 | 0x5 | 0x84 | 0x215 | 0x113 | 0x100 | 0x20a | 0x200
            ..=0x202 | 0x2a3 | 0x14 | 0xf
    ) {
        return win::DefWindowProcW(h, msg, wp, lp);
    }
    STATE.with(|s| {
        let Ok(mut locked) = s.try_borrow_mut() else {
            return win::DefWindowProcW(h, msg, wp, lp);
        };
        let Some(a) = locked.as_mut() else {
            return win::DefWindowProcW(h, msg, wp, lp);
        };
        match msg {
            DISPLAY => {
                a.preserve = PREVIOUS.load(SeqCst);
                a.period = PERIOD.load(SeqCst);
                a.switch(TARGET.load(SeqCst));
                win::ShowWindow(h, if IsIconic(h) != 0 { 9 } else { 5 });
                win::SetForegroundWindow(h);
                a.show_meter();
            }
            WAKE => a.poll(),
            0x10 => a.hide(),
            0x5 if wp == 1 => {
                win::KillTimer(h, 1);
                a.forget();
            }
            0x5 if wp == 0 && IsWindowVisible(h) != 0 => {
                a.show_meter();
                if a.page <= 1 && !a.loading && a.model.rows.is_empty() {
                    a.load();
                }
            }
            0x113 if wp == 1 && IsWindowVisible(h) != 0 && IsIconic(h) == 0 => a.tick(),
            0x84 => {
                let mut r = win::Rect::default();
                if GetWindowRect(h, &mut r) != 0 {
                    let x = (lp as i16 as i32 - r.l) * 96 / a.dpi;
                    let y = ((lp >> 16) as i16 as i32 - r.t) * 96 / a.dpi;
                    if (0..65).contains(&y) && ui::hit(a, x, y).is_none() {
                        return 2;
                    }
                }
                return 1;
            }
            0x215 => a.press = None,
            0x100 => match wp {
                27 => a.hide(),
                33 => a.scroll(-5),
                34 => a.scroll(5),
                38 => a.scroll(-1),
                40 => a.scroll(1),
                116 => a.switch(a.page),
                _ => return win::DefWindowProcW(h, msg, wp, lp),
            },
            0x20a => a.scroll(if (wp >> 16) as i16 > 0 { -3 } else { 3 }),
            0x200 | 0x201 | 0x202 => {
                let x = lp as i16 as i32 * 96 / a.dpi;
                let y = (lp >> 16) as i16 as i32 * 96 / a.dpi;
                let hit = ui::hit(a, x, y);
                if msg == 0x201 {
                    a.press = hit;
                    if matches!(hit, Some(Action::Slider | Action::Scroll)) {
                        SetCapture(h);
                        a.drag(x, y);
                    }
                } else if msg == 0x202 {
                    if matches!(a.press, Some(Action::Slider | Action::Scroll)) {
                        a.drag(x, y);
                        a.press = None;
                        ReleaseCapture();
                        return 0;
                    }
                    if let Some(act) = a.press.take().filter(|v| Some(*v) == hit) {
                        a.action(act);
                        // A modal confirmation dispatches nested messages. Drain
                        // any asynchronous updates that arrived in the dialog.
                        a.poll();
                    }
                } else {
                    if matches!(a.press, Some(Action::Slider | Action::Scroll)) {
                        a.drag(x, y);
                        return 0;
                    }
                    if !a.tracking {
                        let mut e = Track {
                            size: std::mem::size_of::<Track>() as u32,
                            flags: 2,
                            hwnd: h,
                            delay: 0,
                        };
                        a.tracking = TrackMouseEvent(&mut e) != 0;
                    }
                    if a.hover != hit {
                        a.hover = hit;
                        a.invalidate()
                    }
                    if hit.is_some() && !matches!(hit, Some(Action::Bytes(..))) {
                        win::SetCursor(win::LoadCursorW(0, 32649 as *const u16));
                    }
                }
            }
            0x2a3 => {
                a.tracking = false;
                a.hover = None;
                if !matches!(a.press, Some(Action::Slider | Action::Scroll)) {
                    a.press = None;
                }
                a.invalidate();
            }
            0x14 => return 1,
            0xf => {
                let mut p: win::Paint = zeroed();
                let dc = win::BeginPaint(h, &mut p);
                ui::paint(a, dc);
                win::EndPaint(h, &p);
            }
            _ => return win::DefWindowProcW(h, msg, wp, lp),
        }
        0
    })
}
unsafe fn run() {
    let cls = wide("Qingzhou.Dragon.Rust.Tools");
    let inst = win::GetModuleHandleW(null());
    let art = win::LoadImageW(inst, 1 as *const u16, 1, 128, 128, 0);
    let c = win::Class {
        style: 0,
        proc: window,
        cls: 0,
        extra: 0,
        module: inst,
        icon: art,
        cursor: win::LoadCursorW(0, 32512 as *const u16),
        bg: 0,
        menu: null(),
        name: cls.as_ptr(),
    };
    if win::RegisterClassW(&c) == 0 && win::GetLastError() != 1410 {
        return;
    }
    let mut monitor: win::Monitor = zeroed();
    monitor.cb = std::mem::size_of::<win::Monitor>() as u32;
    if win::GetMonitorInfoW(win::MonitorFromPoint(win::cursor(), 2), &mut monitor) == 0 {
        return;
    }
    let area = monitor.area;
    let dpi = (win::GetDpiForSystem() as i32)
        .clamp(96, 240)
        .min(((area.r - area.l - 40) * 96 / ui::W).max(68))
        .min(((area.b - area.t - 16) * 96 / ui::HEIGHT).max(68));
    let style = 0x800a0000;
    let mut r = win::Rect {
        l: 0,
        t: 0,
        r: ui::px(ui::W, dpi),
        b: ui::px(ui::HEIGHT, dpi),
    };
    AdjustWindowRectEx(&mut r, style, 0, 0);
    let (w, y) = (r.r - r.l, r.b - r.t);
    let h = win::CreateWindowExW(
        0,
        cls.as_ptr(),
        wide("好能吃的大肥龙　·　工具箱").as_ptr(),
        style,
        area.l + (area.r - area.l - w) / 2,
        area.t + (area.b - area.t - y) / 2,
        w,
        y,
        0,
        0,
        inst,
        null(),
    );
    if h == 0 {
        return;
    }
    let radius = ui::px(34, dpi);
    let region = win::CreateRoundRectRgn(0, 0, w + 1, y + 1, radius, radius);
    if region != 0 && win::SetWindowRgn(h, region, 0) == 0 {
        win::DeleteObject(region);
    }
    STATE.with(|s| *s.borrow_mut() = Some(State::new(h, dpi, art)));
    HANDLE.store(h, SeqCst);
    post(h, DISPLAY);
    let mut m: win::Msg = zeroed();
    while win::GetMessageW(&mut m, 0, 0, 0) > 0 {
        win::TranslateMessage(&m);
        win::DispatchMessageW(&m);
    }
    STATE.with(|s| *s.borrow_mut() = None);
    crate::lettering::release();
    DestroyWindow(h);
    if art != 0 {
        win::DestroyIcon(art);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exit_controls_require_fresh_selection() {
        let mut s = State::new(0, 96, 0);
        s.model.rows.push(Row::new(
            "模拟进程",
            "请求退出",
            "",
            1024,
            Some(exit::dummy_ticket()),
        ));
        assert_eq!(ui::hit(&s, 247, 147), Some(Action::Tick(0)));
        assert_eq!(ui::hit(&s, 817, 555), None);
        s.model.choose(0);
        assert_eq!(ui::hit(&s, 817, 555), Some(Action::Submit(true)));
        assert_eq!(ui::hit(&s, 616, 555), Some(Action::Submit(false)));
        s.page = 1;
        assert_eq!(ui::hit(&s, 817, 555), Some(Action::Submit(false)));
        s.forget();
        assert_eq!(s.model.selected().count(), 0);
        assert_eq!(ui::hit(&s, 817, 555), None);
        s.page = 2;
        assert_eq!(ui::hit(&s, 257, 556), Some(Action::Flush));
        s.testing = true;
        assert_eq!(ui::hit(&s, 257, 556), None);
        assert_eq!(ui::hit(&s, 781, 121), None);
        s.page = 3;
        assert_eq!(ui::hit(&s, 565, 479), Some(Action::System(7)));
        s.page = 4;
        assert_eq!(ui::hit(&s, 421, 145), Some(Action::OverviewBoost));
        s.page = 5;
        assert_eq!(ui::hit(&s, 826, 132), Some(Action::Toggle(0)));
        assert_eq!(ui::hit(&s, 705, 426), Some(Action::Slider));
        s.page = 6;
        assert_eq!(ui::hit(&s, 748, 105), Some(Action::Period(1)));
    }
    #[test]
    fn stale_selection_and_read_only() {
        let mut m = Selection::default();
        let old = m.epoch;
        m.rows.push(Row::new("只读", "仅查看", "", 10, None));
        m.choose(0);
        assert_eq!(m.selected().count(), 0);
        m.reset();
        m.receive(old, vec![Row::new("stale", "old", "", 0, None)]);
        assert!(m.rows.is_empty());
    }
}
