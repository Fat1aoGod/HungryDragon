#![windows_subsystem = "windows"]
mod art;
mod band;
mod boost;
mod draw;
mod icon;
mod lettering;
mod metrics;
mod prefs;
mod shared;
mod toolbox;
mod traffic;
mod win;
use boost::Mode;
use draw::{px, Surface, HGT, N, ROW, TOP, W};
use prefs::{idx, label, Prefs, MODES};
use std::{
    cell::RefCell,
    env, fs,
    mem::{size_of, zeroed},
    ptr::null,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use win::*;
type Row = (String, u64, bool, usize);
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Page {
    Memory,
    Traffic,
    Network,
    Exits,
    History,
}
use Page::{Exits, History, Memory, Network, Traffic};
enum Event {
    List(Mode, Vec<boost::Candidate>),
    Progress(String),
    Done(boost::Report),
    Review(u64, u32, String),
    Observed(u64, String, String),
    ExitsList(u64, Vec<toolbox::Row>),
}
struct App {
    hwnd: H,
    dpi: i32,
    disk: Option<u32>,
    exit_gen: u64,
    exits: Vec<toolbox::Row>,
    exit_loading: bool,
    bounds: (i64, i64),
    action_title: String,
    dismiss_job: bool,
    compact: bool,
    taskbar: u32,
    mem: win::Memory,
    cpu: u32,
    last_times: (u64, u64),
    phase: u32,
    mode: u32,
    band: band::Band,
    prefs: Prefs,
    metrics: metrics::Reading,
    mtx: mpsc::SyncSender<bool>,
    mrx: mpsc::Receiver<metrics::Reading>,
    trace: std::collections::VecDeque<(f64, f64)>,
    page: Page,
    rows: Vec<Row>,
    items: Vec<boost::Candidate>,
    start: usize,
    period: usize,
    working: bool,
    scanning: bool,
    observing: bool,
    hover: i32,
    hot: bool,
    summary: String,
    detail: String,
    progress: String,
    history: String,
    review: String,
    retained: String,
    auto_note: String,
    serial: u64,
    rx: mpsc::Receiver<Event>,
    tx: mpsc::Sender<Event>,
    preserve: u32,
    recent: (u32, Instant),
    shown: bool,
    anchor: Rect,
    panel: Rect,
    pinned: bool,
    away: Option<Instant>,
    arrive: Option<Instant>,
    until: Instant,
    unlock: Instant,
    last_scan: Option<Instant>,
    bench: bool,
    birth: Instant,
    passes: u32,
    largest: usize,
    observe_at: Instant,
    receipt: Option<Duration>,
    receipt_at: Instant,
    job: Instant,
    quiet: Instant,
    notice: String,
    notice_until: Instant,
    active: u32,
}
impl App {
    fn new(hwnd: H, dpi: i32, bench: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let (mtx, mrx) = metrics::start();
        let now = Instant::now();
        let mut a = Self {
            hwnd,
            dpi,
            disk: None,
            exit_gen: 0,
            exits: vec![],
            exit_loading: false,
            bounds: (0, 0),
            action_title: String::new(),
            dismiss_job: false,
            compact: false,
            taskbar: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
            mem: win::Memory::read(),
            cpu: 0,
            last_times: (0, 0),
            phase: 0,
            mode: 0,
            band: band::Band::new(hwnd),
            prefs: Prefs::load(),
            metrics: Default::default(),
            mtx,
            mrx,
            trace: Default::default(),
            page: Memory,
            rows: vec![],
            items: vec![],
            start: 0,
            period: 0,
            working: false,
            scanning: false,
            observing: false,
            hover: -1,
            hot: false,
            summary: String::new(),
            detail: String::new(),
            progress: String::new(),
            history: String::new(),
            review: String::new(),
            retained: String::new(),
            auto_note: String::new(),
            serial: 0,
            rx,
            tx,
            preserve: 0,
            recent: (0, now),
            shown: false,
            anchor: Default::default(),
            panel: Default::default(),
            pinned: false,
            away: None,
            arrive: None,
            until: now,
            unlock: now,
            last_scan: None,
            bench,
            birth: now,
            passes: 0,
            largest: 0,
            observe_at: now,
            receipt: None,
            receipt_at: now,
            job: now,
            quiet: now,
            notice: String::new(),
            notice_until: now,
            active: 0,
        };
        a.samples();
        a
    }
    fn toast(&mut self, msg: &str) {
        self.notice = msg.into();
        self.notice_until = Instant::now() + Duration::from_secs(3);
        self.redraw();
    }
    fn save(&mut self) {
        boost::cancel_auto();
        if !self.bench && self.prefs.save().is_err() {
            self.toast("设置写入失败，本次选择仅临时生效")
        }
        self.publish();
        self.tray(false);
        self.redraw();
    }
    fn samples(&mut self) {
        self.mem = win::Memory::read();
        let (mut idle, mut k, mut u) = (0, 0, 0);
        if unsafe { GetSystemTimes(&mut idle, &mut k, &mut u) } != 0 {
            let t = k + u;
            let (prev, old) = self.last_times;
            if prev > 0 && t > prev {
                self.cpu = 100 - (100 * idle.saturating_sub(old) / (t - prev)).min(100) as u32;
            }
            self.last_times = (t, idle);
        }
        let id = foreground();
        if id != 0 {
            self.recent = (id, Instant::now())
        }
        while let Ok(r) = self.mrx.try_recv() {
            self.metrics = r;
        }
        let _ = self
            .mtx
            .try_send(self.shown || self.prefs.opt.orb || self.bench || toolbox::visible());
        if self.shown {
            self.disk = metrics::system_usage();
        }
        self.publish();
        if self.shown {
            self.trace.push_back(self.metrics.speed);
            if self.trace.len() > 48 {
                self.trace.pop_front();
            }
        }
        if self.prefs.opt.orb {
            band::set_hint(&format!(
                "CPU {}%  ·  GPU {}\n{}  {}",
                self.cpu,
                self.metrics.pct(),
                self.metrics.vram,
                self.metrics.temp
            ));
        }
    }
    fn publish(&self) {
        shared::publish(self.hwnd, &self.prefs, &self.metrics, self.cpu, self.mem);
    }
    fn current(&self) -> u32 {
        let current = foreground();
        if current != 0 {
            current
        } else if self.recent.1.elapsed().as_secs() < 8 {
            self.recent.0
        } else {
            0
        }
    }
    fn tray(&mut self, add: bool) {
        if !self.bench {
            self.band.update(
                add,
                self.mem.load,
                self.mode,
                self.phase,
                self.prefs.opt,
                &self.metrics.down,
                &self.metrics.up,
            );
        }
    }
    fn redraw(&self) {
        if self.shown {
            unsafe {
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
    }
    fn quick_timer(&self) {
        unsafe {
            SetTimer(self.hwnd, 2, 100, 0);
        }
    }
    fn scan(&mut self) {
        if self.scanning || self.working {
            return;
        }
        self.scanning = true;
        self.last_scan = Some(Instant::now());
        let tx = self.tx.clone();
        let p = self.preserve;
        let mode = self.prefs.mode;
        thread::spawn(move || {
            let _ = tx.send(Event::List(mode, boost::panel_scan(p, mode)));
        });
        self.quick_timer();
    }
    fn goto(&mut self, page: Page) {
        if self.working {
            return;
        }
        self.clear_exits();
        if page == Exits {
            self.exit_loading = true;
            let tx = self.tx.clone();
            let g = self.exit_gen;
            let p = self.preserve;
            thread::spawn(move || {
                let _ = tx.send(Event::ExitsList(g, toolbox::exit::scan(0, p)));
            });
        }
        self.page = page;
        self.start = 0;
        self.hover = -1;
        self.receipt = None;
        self.notice.clear();
        if self.compact {
            self.resize(false)
        }
        if page == Memory {
            self.scan();
        }
        self.redraw();
    }
    fn show(&mut self, page: Page) {
        self.pop(true);
        self.goto(page);
    }
    fn pop(&mut self, pin: bool) {
        boost::cancel_auto();
        if self.bench {
            return;
        }
        self.pinned |= pin;
        if self.shown {
            return;
        }
        self.samples();
        self.preserve = if self.recent.1.elapsed().as_secs() < 6 {
            self.recent.0
        } else {
            0
        };
        self.shown = true;
        self.disk = metrics::system_usage();
        self.compact = false;
        self.active = self.current();
        let _ = self.mtx.try_send(true);
        self.start = 0;
        self.hover = -1;
        self.hot = false;
        self.away = None;
        let c = cursor();
        self.anchor = tray_bounds(self.hwnd);
        if !self.anchor.has(c) {
            self.anchor = Rect {
                l: c.x - 9,
                t: c.y - 9,
                r: c.x + 9,
                b: c.y + 9,
            };
        }
        unsafe {
            let mut m: Monitor = zeroed();
            m.cb = size_of::<Monitor>() as u32;
            GetMonitorInfoW(MonitorFromPoint(c, 2), &mut m);
            let a = m.area;
            self.dpi = (GetDpiForSystem() as i32)
                .clamp(96, 240)
                .min(((a.b - a.t - 12) * 96 / HGT).max(70))
                .min(((a.r - a.l - 12) * 96 / W).max(70));
            let w = px(W, self.dpi);
            let h = px(HGT, self.dpi);
            let x = (c.x - w / 2).min(a.r - w - 6).max(a.l + 6);
            let mut y = self.anchor.t - h - 6;
            if y < a.t {
                y = self.anchor.b + 6;
            }
            let y = y.min(a.b - h - 6).max(a.t + 6);
            self.panel = Rect {
                l: x,
                t: y,
                r: x + w,
                b: y + h,
            };
            let round = px(30, self.dpi);
            let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, round, round);
            if region != 0 && SetWindowRgn(self.hwnd, region, 0) == 0 {
                DeleteObject(region);
            }
            SetWindowPos(self.hwnd, -1, x, y, w, h, 0x0010 | 0x0040);
        }
        self.phase = 0;
        self.mode = if self.working { 2 } else { 1 };
        self.until = Instant::now() + Duration::from_millis(1200);
        self.quick_timer();
        self.scan();
        self.redraw();
    }
    fn resize(&mut self, compact: bool) {
        self.compact = compact;
        if !self.shown || self.bench {
            return;
        }
        let (w, h) = if compact { (338, 154) } else { (W, HGT) };
        let (w, h) = (px(w, self.dpi), px(h, self.dpi));
        let c = Pt {
            x: (self.anchor.l + self.anchor.r) / 2,
            y: (self.anchor.t + self.anchor.b) / 2,
        };
        unsafe {
            let mut m: Monitor = zeroed();
            m.cb = size_of::<Monitor>() as u32;
            if GetMonitorInfoW(MonitorFromPoint(c, 2), &mut m) == 0 {
                return;
            }
            let a = m.area;
            let x = (c.x - w / 2).min(a.r - w - 6).max(a.l + 6);
            let mut y = self.anchor.t - h - 6;
            if y < a.t {
                y = self.anchor.b + 6
            }
            let y = y.min(a.b - h - 6).max(a.t + 6);
            self.panel = Rect {
                l: x,
                t: y,
                r: x + w,
                b: y + h,
            };
            let round = px(34, self.dpi);
            let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, round, round);
            if region != 0 && SetWindowRgn(self.hwnd, region, 0) == 0 {
                DeleteObject(region);
            }
            SetWindowPos(self.hwnd, -1, x, y, w, h, 0x0010 | 0x0040);
        }
        self.redraw();
    }
    fn clear_exits(&mut self) {
        self.exits.clear();
        self.exit_gen += 1;
        self.exit_loading = false;
    }
    fn hide(&mut self) {
        if self.working {
            self.dismiss_job = true;
        }
        self.clear_exits();
        self.compact = false;
        self.shown = false;
        self.pinned = false;
        self.arrive = None;
        self.away = None;
        self.page = Memory;
        self.receipt = None;
        self.notice.clear();
        if !self.working {
            self.mode = 0;
            self.tray(false);
        }
        unsafe {
            ShowWindow(self.hwnd, 0);
        }
        art::release();
        lettering::release();
    }

    fn boost(&mut self, shortcut: bool, whole: bool, override_mode: Option<Mode>) {
        self.execute(shortcut, whole, override_mode, None);
    }
    fn execute(
        &mut self,
        shortcut: bool,
        whole: bool,
        override_mode: Option<Mode>,
        extra: Option<bool>,
    ) {
        if self.bench || self.working {
            return;
        }
        if toolbox::busy() {
            self.toast("请等工具箱里的操作完成");
            return;
        }
        self.pop(true);
        let now = Instant::now();
        if self.unlock > now && extra != Some(false) {
            self.toast(&format!(
                "正在复测，{} 秒后可再加速",
                (self.unlock - now).as_secs() + 1
            ));
            return;
        }
        let mode = override_mode.unwrap_or(self.prefs.mode);
        if whole && !confirm(self.hwnd,"整机回收","Windows 会回收整机内存，前台、游戏和未勾选的应用也会受影响。不会关闭程序，切换应用时可能短暂卡顿。\n\n继续吗？"){return}
        let mut tickets = Vec::new();
        if let Some(recover) = extra {
            if self.page != Exits {
                return;
            }
            let names = self
                .exits
                .iter()
                .filter(|r| r.checked && r.ticket.is_some())
                .map(|r| r.name.clone())
                .collect::<Vec<_>>();
            if names.is_empty() {
                self.toast("请先勾选要关闭的后台");
                return;
            }
            let flags = if recover {
                "再按强力档勾选回收内存。"
            } else {
                ""
            };
            if !confirm(self.hwnd,"确认本次关闭",&format!("仅处理本次选择的 {} 项。已选组件会直接结束，窗口程序将被请求退出，已选服务只停止本次。请先保存工作。{}\n\n{}\n\n继续吗？",names.len(),flags,names.join("、"))){return}
            for r in &mut self.exits {
                if r.checked {
                    if let Some(t) = r.ticket.take() {
                        tickets.push((r.name.clone(), t))
                    }
                }
            }
        }
        self.clear_exits();
        self.page = Memory;
        let chosen = self
            .items
            .iter()
            .zip(&self.rows)
            .filter(|(c, r)| r.2 && !c.view_only)
            .map(|(c, _)| c.clone())
            .collect::<Vec<_>>();
        if !whole && !shortcut && chosen.is_empty() {
            self.toast("还没有勾选能回收的后台");
            return;
        }
        self.receipt = None;
        self.dismiss_job = false;
        self.action_title = if whole {
            "整机回收"
        } else if extra == Some(false) {
            "可选关闭"
        } else {
            label(mode)
        }
        .into();
        self.working = true;
        boost::cancel_auto();
        self.resize(true);
        toolbox::set_boosting(true);
        self.job = Instant::now();
        self.serial += 1;
        let seq = self.serial;
        self.mode = 2;
        self.phase = 0;
        self.notice.clear();
        self.progress = "正在核对窗口和进程".into();
        let picks = self.prefs.sets[idx(mode)].clone();
        let tx = self.tx.clone();
        let mut p = self.current();
        if p == 0 {
            p = self.preserve;
        }
        thread::spawn(move || {
            let callback = |s: &str| {
                let _ = tx.send(Event::Progress(s.into()));
            };
            let mut exits = Vec::new();
            let (mut closed, mut pending, mut skipped) = (0, 0, 0);
            let before = extra.map(|_| boost::available_mib());
            for (name, ticket) in tickets {
                callback(&format!("正在处理 {name}"));
                let status = match toolbox::exit::apply(ticket, p) {
                    Some(true) => {
                        closed += 1;
                        "已关闭"
                    }
                    Some(false) => {
                        pending += 1;
                        "等待确认"
                    }
                    None => {
                        skipped += 1;
                        "已跳过"
                    }
                };
                exits.push(format!("{name} · {status}"));
            }
            let mut r = if extra == Some(false) {
                let mut report = boost::Report::default();
                report.delay_ms = 10000;
                report.after_mib = boost::available_mib();
                report
            } else if whole {
                boost::whole(mode, callback)
            } else {
                let list = if shortcut {
                    boost::scan_mode(p, mode)
                        .into_iter()
                        .filter(|c| {
                            picks
                                .get(&c.key.to_lowercase())
                                .copied()
                                .unwrap_or(c.default_on)
                        })
                        .collect()
                } else {
                    chosen
                };
                boost::run(&list, p, mode, callback)
            };
            if let Some(b) = before {
                r.before_mib = b;
                r.closed += closed;
                r.pending += pending;
                r.skipped += skipped;
                if !exits.is_empty() {
                    r.detail = exits.join("\n") + "\n" + &r.detail;
                    if closed + pending > 0 {
                        r.message.clear()
                    }
                }
            }
            let again = r.whole || r.closed + r.trimmed + r.pending > 0;
            boost::record_manual(&r);
            if tx.send(Event::Done(r.clone())).is_ok() && again {
                let t = Instant::now();
                thread::sleep(Duration::from_millis(r.delay_ms));
                if tx.send(Event::Review(seq, 10, boost::review(&r))).is_ok() && r.whole {
                    thread::sleep(
                        Duration::from_millis(r.delay_ms + 20000).saturating_sub(t.elapsed()),
                    );
                    let _ = tx.send(Event::Review(seq, 30, boost::review(&r)));
                }
            }
        });
        self.quick_timer();
        self.redraw();
    }
    fn done(&mut self, r: boost::Report) {
        self.working = false;
        toolbox::set_boosting(false);
        self.phase = 0;
        let now = Instant::now();
        let did = r.whole || r.closed + r.pending + r.trimmed > 0;
        self.mode = if did && r.after_mib > r.before_mib {
            3
        } else {
            0
        };
        self.until = now + Duration::from_millis(1300);
        if did {
            self.unlock = now + Duration::from_secs(if r.whole { 30 } else { 12 });
        }
        self.summary = if !r.message.is_empty() {
            r.message.clone()
        } else if r.before_mib >= 0 && r.after_mib >= 0 {
            format!("整机可用  {}", draw::signed(r.after_mib - r.before_mib))
        } else {
            "已完成，内存读数不可用".into()
        };
        self.detail = if r.whole {
            "整机回收 · 未关闭程序".into()
        } else {
            format!(
                "回收 {} 个 · 退出 {} 个 · 跳过 {} 个",
                r.trimmed, r.closed, r.skipped
            )
        };
        self.history = format!(
            "{}   ·   {:.1} 秒\n{}\n{} · 等待退出 {} 个\n进程独占内存合计减少 {}\n{}",
            traffic::stamp(),
            self.job.elapsed().as_secs_f64(),
            self.summary,
            self.detail,
            r.pending,
            draw::size(r.saved_mib.max(0) as u64),
            r.detail
        );
        self.bounds = (r.before_mib, r.after_mib);
        self.review = String::new();
        self.retained.clear();
        if self.dismiss_job {
            self.mode = 0;
            self.tray(false);
            return;
        }
        self.pop(true);
        self.resize(true);
        self.page = Memory;
        self.start = 0;
        self.receipt = Some(Duration::from_secs(6));
        self.receipt_at = now;
        self.scan();
        self.redraw();
        self.tray(false);
        self.quick_timer();
    }
    fn poll(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Event::Observed(seq, retained, auto_note) => {
                    self.observing = false;
                    if seq == self.serial && !self.working {
                        self.retained = retained;
                    }
                    self.auto_note = auto_note;
                    if self.page == History && self.shown {
                        self.scroll(0);
                    }
                }
                Event::ExitsList(g, rows) => {
                    if self.page == Exits && g == self.exit_gen {
                        self.exits = rows;
                        self.exit_loading = false;
                        self.redraw();
                    }
                }
                Event::List(mode, mut list) => {
                    self.scanning = false;
                    if mode != self.prefs.mode {
                        self.scan();
                        continue;
                    }
                    self.passes += 1;
                    self.largest = self.largest.max(list.len());
                    if !self.working {
                        let picks = &self.prefs.sets[idx(mode)];
                        boost::group_panel(&mut list, mode, picks);
                        self.rows = list
                            .iter()
                            .map(|c| {
                                (
                                    c.name.clone(),
                                    c.mib,
                                    !c.view_only
                                        && picks
                                            .get(&c.key.to_lowercase())
                                            .copied()
                                            .unwrap_or(c.default_on),
                                    c.count,
                                )
                            })
                            .collect();
                        self.items = list;
                        if self.page == Memory {
                            self.scroll(0)
                        }
                    }
                }
                Event::Progress(s) => {
                    self.progress = s;
                    self.redraw();
                }
                Event::Done(r) => self.done(r),
                Event::Review(s, t, line) => {
                    if s == self.serial {
                        self.review.push_str(&format!("\n{t} 秒后复测\n{line}\n"));
                        self.redraw();
                    }
                }
            }
        }
    }
    fn has_history(&self) -> bool {
        !self.history.is_empty() || !self.auto_note.is_empty()
    }
    fn log_sections(&self) -> [&str; 4] {
        [&self.retained, &self.auto_note, &self.review, &self.history]
    }
    fn lines(&self) -> Vec<String> {
        if !self.has_history() {
            return vec!["这里会保留上一次加速结果和复测记录。".into()];
        }
        let mut lines = vec![];
        for text in self.log_sections() {
            for src in text.trim().lines() {
                let (mut buf, mut width) = (String::new(), 0);
                for c in src.chars() {
                    width += if c.is_ascii() { 1 } else { 2 };
                    if width > 49 {
                        lines.push(std::mem::take(&mut buf));
                        width = 2
                    }
                    buf.push(c);
                }
                lines.push(buf);
            }
        }
        lines
    }
    fn scroll(&mut self, d: i32) {
        let (count, num) = match self.page {
            Memory => (self.layout().len(), 5),
            Traffic => (traffic::view(self.period).rows.len(), 4),
            History => (self.lines().len(), 6),
            Exits => (self.exits.len(), 3),
            Network => return,
        };
        self.start = self
            .start
            .saturating_add_signed(d as isize)
            .min(count.saturating_sub(num));
        self.redraw()
    }
    fn tick(&mut self, id: usize) {
        if id == 83 {
            self.tray(false);
            return;
        }
        self.poll();
        let now = Instant::now();
        if id == 1 {
            self.samples();
            self.tray(false);
            if now >= self.observe_at && !self.observing && !self.working {
                self.observe_at = now + Duration::from_secs(5);
                self.observing = true;
                let tx = self.tx.clone();
                let p = self.current();
                let seq = self.serial;
                let mode = self.prefs.mode;
                let auto = (self.prefs.adaptive
                    && !self.bench
                    && !self.shown
                    && !toolbox::busy()
                    && !toolbox::visible()
                    && now >= self.unlock)
                    .then(|| self.prefs.sets[idx(mode)].clone());
                let epoch = boost::auto_epoch();
                thread::spawn(move || {
                    let (retained, auto_note) = boost::monitor(p, mode, auto, epoch);
                    let _ = tx.send(Event::Observed(seq, retained, auto_note));
                });
            }
            if self.bench && self.birth.elapsed().as_secs() >= 50 {
                unsafe {
                    PostQuitMessage(0);
                }
            }
            if (self.bench || self.shown && self.page == Memory && self.hover < 0)
                && self.last_scan.is_none_or(|t| t.elapsed().as_secs() >= 5)
            {
                self.scan();
            }
            self.redraw();
            return;
        }
        let p = cursor();
        if let Some(at) = self.arrive {
            if !self.anchor.has(p) {
                self.arrive = None;
            } else if at.elapsed() >= Duration::from_millis(260) {
                self.arrive = None;
                self.pop(false);
            }
        }
        if self.shown {
            if unsafe { GetAsyncKeyState(27) } < 0 {
                self.hide();
                return;
            }
            if !self.panel.has(p) {
                self.hover = -1;
            }
            let over = self.panel.has(p) || self.anchor.has(p);
            let active = foreground();
            if active != 0 && self.active != 0 && self.active != active && !self.working {
                self.hide();
                return;
            }
            if let Some(left) = self.receipt {
                if !self.panel.has(p) {
                    let left = left.saturating_sub(now.saturating_duration_since(self.receipt_at));
                    if left.is_zero() {
                        self.hide();
                        return;
                    }
                    self.receipt = Some(left);
                }
                self.receipt_at = now;
                self.redraw();
            } else if !over && !self.working {
                let start = self.away.get_or_insert(now);
                if start.elapsed() > Duration::from_millis(if self.pinned { 6500 } else { 580 }) {
                    self.hide();
                    return;
                }
            } else {
                self.away = None
            }
        }
        if self.mode != 0 {
            self.phase = (self.phase + 1) % 12;
            if !self.working && now >= self.until {
                self.phase = 0;
                self.mode = 0;
            }
            self.tray(false);
            self.redraw();
        }
        if !self.shown && !self.scanning && !self.working && self.arrive.is_none() && self.mode == 0
        {
            unsafe {
                KillTimer(self.hwnd, 2);
            }
        }
    }
    fn open_tool(&mut self, k: usize) {
        boost::cancel_auto();
        self.publish();
        toolbox::preserve(self.current());
        self.hide();
        self.quiet = Instant::now() + Duration::from_millis(600);
        toolbox::open(k);
    }
    fn mode_change(&mut self, m: Mode) {
        if self.working {
            return;
        }
        self.prefs.mode = m;
        self.rows.clear();
        self.items.clear();
        self.save();
        self.goto(Memory);
    }
    fn setting(&mut self, i: i32, x: i32) {
        let o = &mut self.prefs.opt;
        match i {
            0 => {
                if !self.prefs.toggle_startup() {
                    self.toast("登录启动项未能修改")
                }
            }
            1 => o.pet = !o.pet,
            2 => o.embedded = !o.embedded,
            3 => o.orb = !o.orb,
            4 => {
                o.dragon = !o.dragon;
                o.orb = true
            }
            5 => o.speed = !o.speed,
            6 => o.snap = !o.snap,
            7 => o.hide_full = !o.hide_full,
            8 => o.opacity = (o.opacity + if x < 321 { -5 } else { 5 }).clamp(45, 100),
            9 => {
                o.x = i32::MIN;
                o.y = i32::MIN;
                o.size = 126;
            }
            _ => return,
        }
        self.save()
    }
    fn copy(&mut self, msg: String) {
        if clipboard(self.hwnd, &msg) {
            self.toast("已复制到剪贴板")
        } else {
            self.toast("剪贴板正在使用，请稍后再试")
        }
    }

    fn layout(&self) -> Vec<(Option<usize>, String, u64)> {
        let mut slots: Vec<(Option<usize>, String, u64)> = vec![];
        let mut heading = 0;
        for (i, r) in self.rows.iter().enumerate() {
            let cat = self
                .items
                .get(i)
                .map(|c| c.category.as_str())
                .unwrap_or(if i < 3 {
                    "AI 工具 · 优先回收"
                } else {
                    "后台应用 · 只回收内存"
                });
            if slots.is_empty() || slots[heading].1 != cat {
                heading = slots.len();
                slots.push((None, cat.to_owned(), 0));
            }
            slots[heading].2 += r.1;
            slots.push((Some(i), String::new(), 0));
        }
        slots
    }
    fn click(&mut self, x: i32, y: i32) {
        self.pinned = true;
        if self.compact {
            if x >= 300 && y < 40 {
                self.hide()
            } else if !self.working && x >= 249 && y >= 110 {
                self.goto(History);
            }
            return;
        }
        if y < 44 && x >= 267 {
            if x >= 335 {
                self.hide()
            } else if x >= 300 {
                self.open_tool(4)
            } else if !self.has_history() {
                self.toast("还没有加速记录")
            } else {
                self.goto(if self.page == History {
                    Memory
                } else {
                    History
                })
            }
            return;
        }
        if (222..262).contains(&y) {
            self.goto([Memory, Network, Traffic, Exits][((x - 5).max(0) / 92).min(3) as usize]);
            return;
        }
        if y < 262 {
            return;
        }
        let rail = match self.page {
            Traffic => 375..480,
            Memory | History => 266..438,
            Exits => 265..421,
            Network => 0..0,
        };
        if x >= 358 && rail.contains(&y) {
            self.scroll(if y > (rail.start + rail.end) / 2 {
                1
            } else {
                -1
            });
            return;
        }
        let i = (y - TOP).div_euclid(ROW);
        match self.page {
            Memory | History => {
                if (0..N as i32).contains(&i) && self.page == Memory {
                    if let Some((Some(j), _, _)) = self.layout().get(self.start + i as usize) {
                        let j = *j;
                        if let Some(c) = self.items.get(j) {
                            if c.view_only {
                                self.toast("这个进程仅供查看");
                                return;
                            }
                            let r = &mut self.rows[j];
                            r.2 = !r.2;
                            self.prefs.choose(&c.key, r.2);
                            self.save();
                        }
                    }
                } else if (266..437).contains(&y) && self.page == History {
                    if y < 294 {
                        self.goto(Memory)
                    } else {
                        self.copy(self.log_sections().join("\n"))
                    }
                } else if (480..532).contains(&y) {
                    if (18..184).contains(&x) {
                        self.mode_change(MODES[((x - 20).max(0) / 54).min(2) as usize]);
                    }
                    if (193..362).contains(&x) {
                        self.boost(false, false, None)
                    }
                }
            }
            Network => {
                if (411..466).contains(&y) {
                    toolbox::net_link(x >= 190)
                }
                if (476..530).contains(&y) {
                    self.open_tool(2)
                }
            }
            Traffic => {
                if y < 308 && x < 186 {
                    self.period = ((x - 20).max(0) / 53).min(2) as usize;
                    self.start = 0;
                } else if (375..481).contains(&y) {
                    if let Some(r) = traffic::view(self.period)
                        .rows
                        .get(self.start + (y - 375) as usize / 26)
                    {
                        info(
                            self.hwnd,
                            "节点流量",
                            &format!(
                                "{}\n\n下载   {} 字节\n上传   {} 字节\n合计   {} 字节",
                                r.name,
                                r.down,
                                r.up,
                                r.down.saturating_add(r.up)
                            ),
                        );
                    }
                } else if y >= 490 && x > 240 {
                    self.publish();
                    self.hide();
                    toolbox::open_nodes(self.period);
                }
            }
            Exits => {
                if (265..421).contains(&y) {
                    let j = self.start + ((y - 265) / 52) as usize;
                    if let Some(r) = self.exits.get_mut(j) {
                        if r.ticket.is_some() {
                            r.checked = !r.checked;
                        }
                    }
                } else if y >= 480 && y < 530 {
                    if (20..175).contains(&x) || (186..362).contains(&x) {
                        self.execute(true, false, Some(Mode::Strong), Some(x >= 186));
                    }
                }
            }
        }
        self.redraw()
    }
    fn whole(&mut self) {
        self.boost(false, true, None)
    }
    fn quit(&mut self) {
        boost::cancel_auto();
        if self.working || toolbox::busy() {
            self.toast("正在执行操作，完成后可以退出");
            return;
        }
        unsafe {
            PostQuitMessage(0);
        }
    }
    fn tray_event(&mut self, ev: u32) {
        match ev {
            0x200 if !self.shown && self.arrive.is_none() && Instant::now() >= self.quiet => {
                self.anchor = tray_bounds(self.hwnd);
                self.arrive = Some(Instant::now());
                self.quick_timer();
            }
            0x202 => {
                self.arrive = None;
                self.pop(true);
            }
            0x203 => {
                self.arrive = None;
                self.boost(true, false, None);
            }
            0x205 => {
                boost::cancel_auto();
                self.hide();
                let cmd = menu(self.hwnd, &self.prefs);
                self.quiet = Instant::now() + Duration::from_millis(550);
                match cmd {
                    1 => self.show(Memory),
                    2 => self.boost(true, false, None),
                    3 => self.open_tool(6),
                    4 => self.quit(),
                    5 => self.whole(),
                    6 => self.open_tool(4),
                    7 => self.open_tool(5),
                    8 => self.show(History),
                    10..=13 => self.open_tool((cmd - 10) as usize),
                    14 => self.setting(1, 0),
                    15 => self.setting(2, 0),
                    16..=18 => {
                        self.prefs.opt.orb = cmd != 18;
                        if cmd != 18 {
                            self.prefs.opt.dragon = cmd == 16;
                        }
                        self.save();
                    }
                    20..=22 => self.mode_change(MODES[(cmd - 20) as usize]),
                    23 => {
                        self.prefs.adaptive = !self.prefs.adaptive;
                        self.save();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
thread_local! {static STATE:RefCell<Option<App>>=const{RefCell::new(None)};}
unsafe extern "system" fn window(hwnd: H, msg: u32, wp: usize, lp: isize) -> isize {
    STATE.with(|st| {
        let Ok(mut data) = st.try_borrow_mut() else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        let Some(a) = data.as_mut() else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        if a.taskbar != 0 && msg == a.taskbar {
            a.tray(true);
            return 0;
        }
        match msg {
            0x14 => return 1,
            0xf => {
                let mut p: Paint = zeroed();
                let dc = BeginPaint(hwnd, &mut p);
                if let Some(s) = Surface::with_size(a.dpi, a.compact) {
                    s.render(a, false);
                    s.show(dc);
                }
                EndPaint(hwnd, &p);
            }
            0x113 => a.tick(wp),
            TRAY => a.tray_event(lp as u32),
            OPEN => a.open_tool(4),
            shared::APPLY => {
                if let Some(o) = shared::pull() {
                    a.prefs.opt = o;
                    a.save();
                }
            }
            shared::LOGIN => a.setting(0, 0),
            shared::QUIT => a.quit(),
            shared::BOOST => a.boost(true, false, None),
            band::MANAGE => a.open_tool(1),
            band::OFF => {
                a.prefs.opt.orb = false;
                a.save();
            }
            band::CHANGED => {
                let (x, y, size) = band::placement();
                let o = &mut a.prefs.opt;
                o.x = x;
                o.y = y;
                o.size = size;
                a.save();
            }
            toolbox::SHOW_PANEL => a.show(Memory),
            toolbox::RECYCLE_STRONG => a.boost(true, false, Some(Mode::Strong)),
            0x100 if wp == 27 => a.hide(),
            0x84 => return 1,
            0x21 => return 3,
            0x83c0 => {
                return (a.band.covered() as isize)
                    | ((a.working as isize) << 1)
                    | ((a.shown as isize) << 2)
                    | ((a.prefs.opt.embedded as isize) << 3)
                    | ((idx(a.prefs.mode) as isize) << 4)
                    | ((traffic::view(2).online as isize) << 6)
                    | ((toolbox::busy() as isize) << 7)
                    | ((a.prefs.adaptive as isize) << 8)
            }
            HIDE => a.hide(),
            0x10 => a.quit(),
            0x2 => PostQuitMessage(0),
            0x11 => return 1,
            0x16 if wp != 0 => PostQuitMessage(0),
            0x200 | 0x202 => {
                let x = (lp as i16 as i32) * 96 / a.dpi;
                let y = ((lp >> 16) as i16 as i32) * 96 / a.dpi;
                if msg == 0x202 {
                    a.click(x, y);
                } else {
                    let hover = match a.page {
                        Traffic if (375..479).contains(&y) => (y - 375) / 26,
                        Memory if (TOP..TOP + ROW * N as i32).contains(&y) => (y - TOP) / ROW,
                        _ => -1,
                    };
                    let hot = x >= 193 && y >= 484;
                    if a.hover != hover || a.hot != hot {
                        a.hover = hover;
                        a.hot = hot;
                        a.redraw();
                    }
                    if y >= 222 || (y < 43 && x >= 267) {
                        SetCursor(LoadCursorW(0, 32649 as *const u16));
                    }
                }
            }
            0x20a => a.scroll(if ((wp >> 16) as i16) > 0 { -2 } else { 2 }),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    })
}
fn app(bench: bool, tray_only: bool) -> Result<(), String> {
    unsafe {
        let name = wide(CLASS);
        let mutex = CreateMutexW(
            null(),
            1,
            wide(if bench {
                r"Local\Qingzhou.4.Bench"
            } else {
                r"Local\Qingzhou.1.Instance"
            })
            .as_ptr(),
        );
        if mutex == 0 {
            return Err("mutex".into());
        }
        if GetLastError() == 183 {
            if !bench {
                let w = FindWindowW(name.as_ptr(), null());
                if w != 0 {
                    PostMessageW(w, OPEN, 0, 0);
                }
            }
            return Ok(());
        }
        let inst = GetModuleHandleW(null());
        let wc = Class {
            style: 0,
            proc: window,
            cls: 0,
            extra: 0,
            module: inst,
            icon: 0,
            cursor: LoadCursorW(0, 32512 as *const u16),
            bg: 0,
            menu: null(),
            name: name.as_ptr(),
        };
        if RegisterClassW(&wc) == 0 {
            return Err("register".into());
        }
        let w = CreateWindowExW(
            0x08000088,
            name.as_ptr(),
            wide("好能吃的大肥龙 · Rust").as_ptr(),
            0x80000000,
            0,
            0,
            W,
            HGT,
            0,
            0,
            inst,
            null(),
        );
        if w == 0 {
            return Err("window".into());
        }
        toolbox::init(w);
        traffic::start();
        let mut a = App::new(w, 96, bench);
        a.tray(true);
        if bench {
            if let Some(canvas) = Surface::new(96) {
                canvas.render(&a, false);
                a.page = Traffic;
                canvas.render(&a, false);
                a.page = Memory;
            }
            a.scan();
        } else if !tray_only {
            PostMessageW(w, OPEN, 0, 0);
        }
        STATE.with(|s| *s.borrow_mut() = Some(a));
        SetTimer(w, 1, 1000, 0);
        if !bench {
            SetTimer(w, 83, 550, 0);
        }
        let mut msg: Msg = zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Stopping the worker marks it offline. Snapshot before shutdown.
        let online = bench && traffic::view(2).online;
        toolbox::shutdown();
        traffic::stop();
        STATE.with(|s| {
            if let Some(a) = s.borrow_mut().take() {
                if bench {
                    let _ = fs::write(
                        "bench.txt",
                        format!("online={} scans={} groups={}", online, a.passes, a.largest),
                    );
                }
            }
        });
        Ok(())
    }
}
fn preview() -> Result<(), String> {
    let mut a = App::new(0, 96, true);
    a.cpu = 17;
    a.mem.total = 32u64 << 30;
    a.mem.free = 13205u64 << 20;
    a.mem.load = 60;
    a.disk = Some(51);
    a.prefs = Prefs::default();
    a.metrics = metrics::Reading {
        cpu: "示例处理器".into(),
        gpu: "示例显卡".into(),
        load: Some(35),
        temp: "49 °C".into(),
        vram: "显存 3.4 / 8.0 GB".into(),
        nic: "以太网".into(),
        down: "1.4 MB/s".into(),
        up: "24 KB/s".into(),
        speed: (0., 0.),
    };
    for i in 0..48 {
        a.trace
            .push_back(((9 + i * 37 % 30) as f64, (14 + i * 11 % 41) as f64));
    }
    a.rows = vec![
        ("示例浏览器".into(), 1024, true, 6),
        ("示例编辑器".into(), 384, true, 4),
        ("示例聊天工具".into(), 256, true, 5),
        ("网页组件".into(), 128, false, 4),
        ("输入法组件".into(), 64, false, 1),
    ];
    let s = Surface::new(96).ok_or("DIB")?;
    s.render(&a, true);
    s.save("panel.bmp").map_err(|e| e.to_string())?;
    a.auto_note = "示例 · 自动回收 · 游戏中\nSteam 网页 · 占用 -182 MB\n2 分钟后 · 1 个进程占用 -155.0 MB\nSteam 网页  -155.0 MB".into();
    for (page, file) in [
        (Traffic, "traffic"),
        (Network, "network"),
        (Exits, "exits"),
        (History, "history"),
    ] {
        a.page = page;
        s.render(&a, true);
        s.save(&format!("{file}.bmp")).map_err(|e| e.to_string())?;
    }
    a.page = Memory;
    let s = Surface::with_size(96, true).ok_or("DIB")?;
    a.compact = true;
    a.bounds = (16000, 17556);
    a.action_title = "强力".into();
    a.receipt = Some(Duration::from_secs(6));
    a.summary = "整机可用  +1.52 GB".into();
    a.detail = "回收 22 个 · 退出 0 个 · 跳过 3 个".into();
    s.render(&a, true);
    s.save("receipt.bmp").map_err(|e| e.to_string())
}
fn main() {
    let command = env::args().nth(1).unwrap_or_default();
    let r = match command.as_str() {
        "--fixture-child" => {
            boost::fixture_child();
            return;
        }
        "--fixture" => {
            boost::fixture().and_then(|t| fs::write("fixture.txt", t).map_err(|e| e.to_string()))
        }
        "--preview" => preview(),
        "--selftest" => selftest(),
        "--bench" => {
            if let Ok(c) = env::current_dir() {
                env::set_var("LOCALAPPDATA", c.join("bench-profile"));
            }
            app(true, true)
        }
        _ => app(false, matches!(command.as_str(), "--ball" | "--tray")),
    };
    lettering::release();
    if let Err(e) = r {
        if matches!(
            command.as_str(),
            "--fixture" | "--preview" | "--bench" | "--selftest"
        ) {
            let _ = fs::write("check-error.txt", e);
        } else if let Some(d) = prefs::home() {
            let _ = fs::create_dir_all(&d);
            let _ = fs::write(
                d.join("rust-error.log"),
                format!("{} {}", traffic::stamp(), e),
            );
        }
        std::process::exit(1);
    }
}
fn selftest() -> Result<(), String> {
    preview()?;
    if !traffic::ledger_check() {
        return Err("traffic schema".into());
    }
    let p = Prefs::load();
    let mut summary = format!(
        "options_ok=true mode={} startup={} embedded={} ledger_ok=true\n",
        label(p.mode),
        p.startup,
        p.opt.embedded
    );
    for m in MODES {
        let rows = boost::scan_mode(0, m);
        summary.push_str(&format!("{} groups={}\n", label(m), rows.len()));
    }
    let (tx, rx) = metrics::start();
    let _ = tx.send(true);
    let sample = rx
        .recv_timeout(Duration::from_secs(10))
        .map_err(|e| e.to_string())?;
    summary.push_str(&format!(
        "cpu={} gpu={} vram={} nic={}\n",
        !sample.cpu.is_empty(),
        sample.load.is_some(),
        !sample.vram.is_empty(),
        !sample.nic.is_empty()
    ));
    fs::write("selftest.txt", summary).map_err(|e| e.to_string())
}
#[cfg(test)]
mod panel_tests {
    use super::*;
    #[test]
    fn classic_tabs_period_mode_and_receipt() {
        let mut app = App::new(0, 96, true);
        app.scanning = true;
        app.click(137, 242);
        assert_eq!(app.page, Network);
        app.click(233, 242);
        assert_eq!(app.page, Traffic);
        app.click(152, 284);
        assert_eq!(app.period, 2);
        app.click(40, 242);
        assert_eq!(app.page, Memory);
        app.summary = "上次回收".into();
        app.history = "保留明细".into();
        app.click(90, 502);
        assert!(app.prefs.mode == Mode::Game);
        assert_eq!(app.summary, "上次回收");
        app.click(282, 22);
        assert_eq!(app.page, History);
        app.click(282, 22);
        assert_eq!(app.page, Memory);
        app.compact = true;
        app.receipt = Some(Duration::from_secs(6));
        app.click(277, 126);
        assert_eq!(app.page, History);
        assert!(app.receipt.is_none() && !app.compact);
        assert_eq!(app.history, "保留明细");
    }
    #[test]
    fn draw_all_card_layouts_at_100_and_150_percent() {
        let mut app = App::new(0, 96, true);
        for dpi in [96, 144] {
            app.dpi = dpi;
            app.compact = false;
            let panel = Surface::new(dpi).unwrap();
            for p in [Memory, Network, Traffic, Exits, History] {
                app.page = p;
                panel.render(&app, true);
            }
            app.compact = true;
            let mini = Surface::with_size(dpi, true).unwrap();
            for running in [true, false] {
                app.working = running;
                mini.render(&app, true);
            }
            art::release();
            lettering::release();
        }
    }
}
