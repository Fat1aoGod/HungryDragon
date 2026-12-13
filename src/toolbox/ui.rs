//! Logical positions mirror the 914 × 614 original. Painting and hit testing share geometry.
use super::{win::*, Action, State, TOOLS};
pub(super) const W: i32 = 914;
pub(super) const HEIGHT: i32 = 614;
pub(super) const CHECKS: [&str; 5] = ["本地连接", "网关", "域名解析", "外网访问", "本机代理"];
const TABS: [&str; 7] = [
    "可选关闭",
    "内存加速",
    "断网急救",
    "系统工具",
    "电脑概览",
    "偏好设置",
    "Clash 节点流量",
];
const SYMBOLS: [&str; 7] = [
    "\u{e7e8}", "\u{e945}", "\u{e968}", "\u{e90f}", "\u{e80f}", "\u{e713}", "\u{e9d9}",
];
const MENU: [(usize, i32); 6] = [(4, 123), (1, 174), (2, 225), (3, 276), (6, 327), (5, 545)];
const PAPER: u32 = 0xf6f6fc;
const WHITE: u32 = 0xffffff;
const TITLE: u32 = 0x272541;
const MUTED: u32 = 0x595870;
const VIOLET: u32 = 0x6348d9;
const TINT: u32 = 0xedeaff;
const MINT: u32 = 0x15827f;
const AMBER: u32 = 0x9a561c;
const BORDER: u32 = 0xe6e4f1;
pub(super) fn px(x: i32, d: i32) -> i32 {
    (x * d + 48) / 96
}
pub(super) fn count(page: usize) -> usize {
    match page {
        0 => 6,
        1 => 7,
        6 => 5,
        _ => 0,
    }
}
pub(super) fn track(page: usize) -> (i32, i32) {
    match page {
        0 => (133, 384),
        1 => (175, 342),
        6 => (275, 243),
        _ => (0, 0),
    }
}
fn amount(b: u64) -> String {
    let m = b as f64 / 1048576.;
    if m >= 1024. {
        format!("{:.2} GB", m / 1024.)
    } else if m < 1. {
        format!("{} KB", b.div_ceil(1024))
    } else {
        format!("{:.0} MB", m)
    }
}
fn bytes(b: u64) -> String {
    let mut v = b as f64;
    let units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];
    let mut i = 0;
    while v >= 1024. && i + 1 < units.len() {
        v /= 1024.;
        i += 1;
    }
    format!(
        "{:.*} {}",
        if i == 0 {
            0
        } else if v < 100. {
            2
        } else {
            1
        },
        v,
        units[i]
    )
}
fn mixed(from: u32, to: u32, num: i32, den: i32) -> u32 {
    let den = den.max(1);
    let n = num.clamp(0, den);
    let f = |s: u32| {
        let a = ((from >> s) & 255) as i32;
        let b = ((to >> s) & 255) as i32;
        ((a * (den - n) + b * n) / den) as u32
    };
    f(16) << 16 | f(8) << 8 | f(0)
}
pub(super) fn hit(a: &State, x: i32, y: i32) -> Option<Action> {
    let at = |l, t, w, h| x >= l && x < l + w && y >= t && y < t + h;
    for (i, top) in MENU {
        if at(15, top, 150, 43) {
            return Some(Action::Tab(i));
        }
    }
    if at(22, 498, 140, 34) {
        return Some(Action::Toggle(5));
    }
    if at(819, 20, 37, 36) {
        return Some(Action::Minimize);
    }
    if at(858, 20, 37, 36) {
        return Some(Action::Hide);
    }
    if matches!(a.page, 2 | 4) && at(698, 21, 104, 36) {
        return Some(Action::Copy);
    }
    if matches!(a.page, 0 | 1 | 6) && a.limit() > 0 {
        let (top, h) = track(a.page);
        if at(863, top, 18, h) {
            return Some(Action::Scroll);
        }
    }
    match a.page {
        0 | 1 => {
            if at(805, 79, 78, 36) && !a.loading && !super::busy() {
                return Some(Action::Refresh);
            }
            if at(690, 79, 104, 36) {
                return Some(Action::Panel);
            }
            if at(698, 21, 104, 36) && !a.details.is_empty() {
                return Some(Action::Details);
            }
            let (top, step) = if a.page == 0 { (133, 64) } else { (175, 46) };
            if at(212, top, 648, 517 - top) {
                let i = ((y - top) / step) as usize + a.model.top;
                if a.model.rows.get(i).is_some_and(|r| r.ticket.is_some()) {
                    return Some(Action::Tick(i));
                }
            }
            if a.model.selected().next().is_some() {
                if a.page == 0 && at(595, 543, 118, 36) {
                    return Some(Action::Submit(false));
                }
                if at(
                    if a.page == 0 { 723 } else { 771 },
                    543,
                    if a.page == 0 { 160 } else { 112 },
                    36,
                ) {
                    return Some(Action::Submit(a.page == 0));
                }
            }
        }
        2 => {
            if !a.testing && at(758, 113, 104, 36) {
                return Some(Action::Start);
            }
            if !a.testing && at(209, 548, 138, 36) {
                return Some(Action::Flush);
            }
            if at(357, 548, 112, 36) {
                return Some(Action::System(8));
            }
            if at(479, 548, 112, 36) {
                return Some(Action::System(9));
            }
        }
        3 => {
            for i in 0..8 {
                if at(209 + (i % 2) * 345, 120 + (i / 2) * 114, 329, 99) {
                    return Some(Action::System(i as usize));
                }
            }
        }
        4 => {
            if at(370, 131, 101, 34) {
                return Some(Action::OverviewBoost);
            }
            if at(780, 530, 84, 36) {
                return Some(Action::Tab(2));
            }
        }
        5 => {
            for i in 0..5 {
                if at(815, 114 + 62 * i, 50, 38) {
                    return Some(Action::Toggle(i as usize));
                }
            }
            if at(500, 411, 303, 38) {
                return Some(Action::Slider);
            }
            if at(625, 513, 98, 36) {
                return Some(Action::Reset);
            }
            if at(729, 513, 154, 36) {
                return Some(Action::Quit);
            }
        }
        6 => {
            for i in 0..3 {
                if at(656 + 68 * i, 94, 68, 30) {
                    return Some(Action::Period(i as usize));
                }
                if at(231 + 216 * i, 153, 196, 45) {
                    return Some(Action::Bytes(usize::MAX, i as usize));
                }
            }
            if at(231, 275, 630, 240) {
                let i = a.model.top + ((y - 275) / 48) as usize;
                if i < a.traffic.rows.len() {
                    let col = if x < 502 {
                        3
                    } else if x < 623 {
                        1
                    } else if x < 744 {
                        2
                    } else {
                        0
                    };
                    return Some(Action::Bytes(i, col));
                }
            }
        }
        _ => (),
    }
    None
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleBitmap(dc: H, w: i32, h: i32) -> H;
    fn CreateSolidBrush(color: u32) -> H;
    fn GetStockObject(which: i32) -> H;
    fn SaveDC(h: H) -> i32;
    fn SelectClipRgn(h: H, region: H) -> i32;
    fn RestoreDC(h: H, index: i32) -> i32;
    fn IntersectClipRect(dc: H, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn RoundRect(dc: H, l: i32, t: i32, r: i32, b: i32, x: i32, y: i32) -> i32;
}
fn rgb(col: u32) -> u32 {
    (col >> 16) | (col & 0xff00) | ((col & 255) << 16)
}
struct Canvas<'a> {
    a: &'a State,
    dc: H,
}
impl Canvas<'_> {
    fn shape(&self, x: i32, y: i32, w: i32, h: i32, r: i32, color: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let p = |v| px(v, self.a.dpi);
        unsafe {
            let b = CreateSolidBrush(rgb(color));
            if b == 0 {
                return;
            }
            let prev = SelectObject(self.dc, b);
            let pen = SelectObject(self.dc, GetStockObject(8));
            // GDI excludes the lower and right edges with a null outline.
            RoundRect(
                self.dc,
                p(x),
                p(y),
                p(x + w) + 1,
                p(y + h) + 1,
                p(r * 2),
                p(r * 2),
            );
            SelectObject(self.dc, pen);
            SelectObject(self.dc, prev);
            DeleteObject(b);
        }
    }
    fn text(
        &self,
        t: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        size: i32,
        color: u32,
        weight: i32,
        align: u32,
    ) {
        if t.is_empty() {
            return;
        }
        let p = |v| px(v, self.a.dpi);
        let mut r = Rect {
            l: p(x),
            t: p(y),
            r: p(x + w),
            b: p(y + h),
        };
        if crate::lettering::paint(self.dc, r, t, p(size), weight, color, align) {
            return;
        }
        let icon = t
            .chars()
            .next()
            .is_some_and(|c| ('\u{e000}'..='\u{f8ff}').contains(&c));
        unsafe {
            let sz = if !icon && size >= 14 { size - 1 } else { size };
            let font = CreateFontW(
                -p(sz),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide(if icon {
                    "Segoe MDL2 Assets"
                } else if t.is_ascii() && sz >= 15 {
                    "Segoe UI"
                } else {
                    "Microsoft YaHei UI"
                })
                .as_ptr(),
            );
            let prev = SelectObject(self.dc, font);
            SetTextColor(self.dc, rgb(color));
            DrawTextW(
                self.dc,
                wide(t).as_ptr(),
                -1,
                &mut r,
                align | 0x8024 | 0x800,
            );
            SelectObject(self.dc, prev);
            DeleteObject(font);
        }
    }

    fn t(&self, t: &str, x: i32, y: i32, w: i32, h: i32, size: i32, color: u32, bold: bool) {
        self.text(t, x, y, w, h, size, color, if bold { 600 } else { 400 }, 0)
    }
    fn clipped(&self, x: i32, y: i32, w: i32, h: i32, draw: impl FnOnce()) {
        unsafe {
            let saved = SaveDC(self.dc);
            if saved == 0 {
                return;
            }
            let p = |v| px(v, self.a.dpi);
            IntersectClipRect(self.dc, p(x), p(y), p(x + w), p(y + h));
            draw();
            RestoreDC(self.dc, saved);
        }
    }
    fn card(&self, x: i32, y: i32, w: i32, h: i32, r: i32, color: u32) {
        self.shape(x, y, w, h, r, BORDER);
        self.shape(x + 1, y + 1, w - 2, h - 2, r - 1, color);
    }
    fn switch(&self, x: i32, y: i32, on: bool, id: usize) {
        self.shape(
            x,
            y,
            42,
            24,
            12,
            if on {
                VIOLET
            } else if self.a.hover == Some(Action::Toggle(id)) {
                0x958cca
            } else {
                0xb5c4cb
            },
        );
        self.shape(x + if on { 21 } else { 3 }, y + 3, 18, 18, 9, WHITE);
    }
    fn button(
        &self,
        id: Action,
        glyph: &str,
        t: &str,
        x: i32,
        y: i32,
        w: i32,
        accent: bool,
        active: bool,
    ) {
        let over = self.a.hover == Some(id);
        let fg = if accent {
            WHITE
        } else if !active {
            0xb7b3cc
        } else {
            TITLE
        };
        if accent {
            self.shape(
                x,
                y,
                w,
                36,
                10,
                if !active {
                    0xb6a7ed
                } else if over {
                    0x5030bc
                } else {
                    VIOLET
                },
            );
        } else {
            self.card(x, y, w, 36, 10, if over { TINT } else { WHITE });
        }
        if !glyph.is_empty() {
            self.text(glyph, x + 12, y, 20, 36, 15, fg, 400, 1);
        }
        let shift = if glyph.is_empty() { 0 } else { 22 };
        self.text(t, x + shift, y, w - shift, 36, 13, fg, 400, 1);
    }
    fn art(&self, name: &str, x: i32, y: i32, w: i32, h: i32) {
        let p = |v| px(v, self.a.dpi);
        crate::art::blit(self.dc, name, p(x), p(y), p(w), p(h));
    }
    fn frame(&self) {
        self.shape(0, 0, W, HEIGHT, 0, 0xcbc8e0);
        self.shape(1, 1, W - 2, HEIGHT - 2, 16, PAPER);
        self.clipped(1, 1, 177, 612, || self.shape(1, 1, 230, 612, 16, 0xfefdff));
        self.shape(178, 1, 1, 612, 0, BORDER);
        self.art("pet", 11, 19, 44, 44);
        self.t("好能吃的大肥龙", 58, 17, 118, 26, 15, TITLE, true);
        self.t("电脑工具箱", 59, 42, 110, 18, 11, MUTED, false);
        self.t("工作台", 24, 91, 130, 24, 12, 0x77748c, false);
        for (i, y) in MENU {
            let active = self.a.page == i || self.a.page == 0 && i == 1;
            if active || self.a.hover == Some(Action::Tab(i)) {
                self.shape(15, y, 150, 43, 10, if active { TINT } else { PAPER });
            }
            let c = if active { VIOLET } else { 0x595775 };
            self.text(SYMBOLS[i], 29, y, 22, 43, 16, c, 400, 1);
            self.t(TABS[i], 62, y, 110, 43, 14, c, active);
        }
        self.shape(23, 480, 134, 1, 0, 0xe5e2f2);
        self.t("桌面悬浮", 25, 500, 80, 28, 14, TITLE, false);
        self.switch(114, 502, self.a.prefs.opt.orb, 5);
        self.t(TABS[self.a.page], 209, 19, 470, 40, 23, TITLE, true);
        if matches!(self.a.page, 2 | 4) {
            self.button(
                Action::Copy,
                "\u{e8c8}",
                "复制简报",
                698,
                21,
                104,
                false,
                true,
            );
        }
        for (i, action) in [Action::Minimize, Action::Hide].into_iter().enumerate() {
            let x = 819 + 38 * i as i32;
            if self.a.hover == Some(action) {
                self.shape(x, 20, 37, 36, 9, TINT);
            }
            self.text(
                if i == 0 { "\u{e921}" } else { "\u{e8bb}" },
                x,
                20,
                37,
                36,
                14,
                MUTED,
                400,
                1,
            );
        }
    }
    fn rail(&self) {
        let a = self.a;
        let limit = a.limit();
        if limit == 0 {
            return;
        }
        let (top, h) = track(a.page);
        let n = count(a.page);
        let thumb = (h * n as i32 / (n + limit) as i32).max(20);
        let y = top + (h - thumb) * a.model.top as i32 / limit as i32;
        self.shape(
            873,
            y,
            4,
            thumb,
            2,
            if a.hover == Some(Action::Scroll) {
                VIOLET
            } else {
                0xcac4e9
            },
        );
    }
    fn list(&self) {
        let a = self.a;
        let exit = a.page == 0;
        let m = &a.model;
        self.t(
            if exit {
                "只处理本次勾选的后台。切页或收起后取消选择。"
            } else {
                "这里可手动关闭窗口。只想回收内存，点「加速面板」。"
            },
            209,
            82,
            468,
            30,
            13,
            MUTED,
            false,
        );
        self.button(
            Action::Panel,
            "\u{e945}",
            "加速面板",
            690,
            79,
            104,
            true,
            true,
        );
        self.button(
            Action::Refresh,
            "\u{e72c}",
            "刷新",
            805,
            79,
            78,
            false,
            !a.loading && !super::busy(),
        );
        if !a.details.is_empty() {
            self.button(Action::Details, "", "上次明细", 698, 21, 104, false, true);
        }
        self.card(209, 130, 674, 392, 16, WHITE);
        if !exit {
            for (label, x) in [("应用", 269), ("内存占用", 531), ("操作", 702)] {
                self.t(label, x, 131, 150, 43, 12, MUTED, false);
            }
            self.shape(210, 174, 672, 1, 0, 0xe5edef);
        }
        if m.rows.is_empty() {
            self.text(
                if a.loading {
                    "正在核对进程和窗口…"
                } else if super::busy() {
                    "正在核对并处理已选项目…"
                } else if exit {
                    "当前没有可单独关闭的后台"
                } else {
                    "没有读到可用的进程信息"
                },
                209,
                285,
                674,
                42,
                17,
                TITLE,
                600,
                1,
            );
            self.text(
                "跳过系统组件、安全软件和正在使用的窗口。",
                209,
                327,
                674,
                30,
                13,
                MUTED,
                400,
                1,
            );
        }
        let (top, step) = if exit { (133, 64) } else { (175, 46) };
        self.clipped(219, top, 647, 517 - top, || {
            for (i, r) in m
                .rows
                .iter()
                .skip(m.top)
                .take(count(a.page) + 1)
                .enumerate()
            {
                let y = top + i as i32 * step;
                let enabled = r.ticket.is_some();
                let by = y + (step - 14) / 2;
                if r.checked || a.hover == Some(Action::Tick(i + m.top)) {
                    self.shape(
                        222,
                        y + 1,
                        633,
                        step - 3,
                        8,
                        if r.checked { TINT } else { PAPER },
                    );
                }
                self.shape(
                    232,
                    by,
                    14,
                    14,
                    0,
                    if r.checked {
                        VIOLET
                    } else if enabled {
                        0x717171
                    } else {
                        0xbcbcbc
                    },
                );
                if r.checked {
                    self.text("\u{e73e}", 232, by, 14, 14, 11, WHITE, 500, 1);
                } else {
                    self.shape(
                        233,
                        by + 1,
                        12,
                        12,
                        0,
                        if enabled { WHITE } else { 0xe6e6e6 },
                    );
                }
                self.t(
                    &r.name,
                    268,
                    if exit { y + 2 } else { y },
                    245,
                    if exit { 30 } else { step },
                    14,
                    TITLE,
                    enabled,
                );
                self.t(
                    &amount(r.bytes),
                    532,
                    y + if exit { 3 } else { 6 },
                    145,
                    23,
                    13,
                    TITLE,
                    false,
                );
                if exit {
                    self.t(r.note, 268, y + 30, 590, 25, 12, MUTED, false);
                } else {
                    let max = m.rows[0].bytes.max(1);
                    self.shape(532, y + 30, 122, 4, 2, 0xecf1f3);
                    self.shape(
                        532,
                        y + 30,
                        (r.bytes as f64 / max as f64 * 122.).round().max(1.) as i32,
                        4,
                        2,
                        if enabled { 0x8065e5 } else { 0xb2adce },
                    );
                }
                self.t(
                    r.kind,
                    703,
                    y,
                    155,
                    if exit { 32 } else { step },
                    12,
                    if !enabled {
                        MUTED
                    } else if r.kind == "停止服务" || r.kind == "结束组件" {
                        AMBER
                    } else {
                        VIOLET
                    },
                    false,
                );
                self.shape(232, y + step - 1, 615, 1, 0, 0xeff3f7);
            }
        });
        self.rail();
        let n = m.selected().count();
        let b = m.selected().map(|r| r.bytes).sum();
        let label = if n > 0 {
            format!("已选 {} 项，当前共占用 {}", n, amount(b))
        } else if exit {
            "仅本次有效 · 默认全不选".into()
        } else {
            "没有选择应用".into()
        };
        self.t(&label, 212, 537, 365, 26, 14, TITLE, true);
        self.t(
            if !a.status.is_empty() {
                &a.status
            } else if exit {
                "强力回收沿用强力档勾选。双击小龙不会执行此页。"
            } else {
                "按内存占用排列。同一应用的多个进程合并显示。"
            },
            212,
            562,
            if exit { 380 } else { 542 },
            24,
            12,
            if a.status.is_empty() { MUTED } else { MINT },
            false,
        );
        if exit {
            self.button(
                Action::Submit(false),
                "",
                "只关所选",
                595,
                543,
                118,
                false,
                n > 0,
            );
        }
        self.button(
            Action::Submit(exit),
            "",
            if exit {
                "关闭并强力回收"
            } else {
                "关闭选中窗口"
            },
            if exit { 723 } else { 771 },
            543,
            if exit { 160 } else { 112 },
            true,
            n > 0,
        );
    }

    fn badge(&self, x: i32, y: i32, n: i32, s: &str, bg: u32, c: u32) {
        self.shape(x, y, n, n, 11, bg);
        self.text(s, x, y, n, n, 17, c, 400, 1);
    }
    fn network(&self) {
        let a = self.a;
        self.card(209, 79, 674, 104, 16, 0xe7f6f1);
        let summary = if a.network_status.is_empty() {
            "断网也能检查网卡、路由器和本机代理。"
        } else {
            &a.network_status
        };
        self.t(summary, 230, 90, 518, 36, 14, TITLE, true);
        self.t(
            "点击后会尝试连接 www.microsoft.com，不改动现有网络配置。",
            230,
            139,
            516,
            24,
            12,
            MUTED,
            false,
        );
        self.button(
            Action::Start,
            "\u{e768}",
            if a.testing {
                "检查中…"
            } else {
                "开始检查"
            },
            758,
            113,
            104,
            true,
            !a.testing,
        );
        self.card(209, 197, 674, 331, 16, WHITE);
        for i in 0..5 {
            let y = 205 + i as i32 * 63;
            let (color, state, t, note) = match &a.network[i] {
                Some(r) => (
                    match r.state {
                        1 => MINT,
                        2 => AMBER,
                        _ => MUTED,
                    },
                    match r.state {
                        1 => "正常",
                        2 => "留意",
                        _ => "跳过",
                    },
                    r.text.as_str(),
                    r.note,
                ),
                None => (
                    MUTED,
                    "待检查",
                    [
                        "检查网卡有没有分到地址",
                        "检查电脑能否联系路由器",
                        "检查网址能否解析成网络地址",
                        "用 HTTPS 测试网站响应",
                        "检查系统代理和本地端口",
                    ][i],
                    if a.testing {
                        "正在等待检查结果…"
                    } else {
                        "点击上方按钮开始"
                    },
                ),
            };
            self.t(CHECKS[i], 230, y, 87, 60, 14, TITLE, true);
            self.t(state, 318, y, 75, 60, 12, color, true);
            self.t(t, 394, y + 6, 466, 24, 14, TITLE, false);
            self.t(note, 394, y + 28, 466, 24, 12, MUTED, false);
            if i < 4 {
                self.shape(230, y + 62, 632, 1, 0, 0xe5edef);
            }
        }
        self.button(
            Action::Flush,
            "\u{e72c}",
            "刷新 DNS 缓存",
            209,
            548,
            138,
            false,
            !a.testing,
        );
        self.button(
            Action::System(8),
            "",
            "打开网络连接",
            357,
            548,
            112,
            false,
            true,
        );
        self.button(
            Action::System(9),
            "",
            "系统代理设置",
            479,
            548,
            112,
            false,
            true,
        );
    }
    fn tools(&self) {
        self.t(
            "打开 Windows 自带工具。还原、清理等操作由你在系统窗口里决定。",
            209,
            79,
            670,
            32,
            13,
            MUTED,
            false,
        );
        let notes = [
            "查看系统保护，手动留一份还原点。",
            "打开向导，查看可回退的时间点。",
            "按时间查程序崩溃、更新和报错。",
            "选择哪些应用能在登录后自己启动。",
            "查看进程、开机影响和 GPU 负载。",
            "选择磁盘，再勾选要清理的文件。",
            "查找、修改或卸载不需要的软件。",
            "查看防护状态与隔离记录。",
        ];
        for (i, &(title, _, icon, _, _)) in TOOLS[..8].iter().enumerate() {
            let x = 209 + (i % 2) as i32 * 345;
            let y = 120 + (i / 2) as i32 * 114;
            let over = self.a.hover == Some(Action::System(i));
            self.card(x, y, 329, 99, 10, if over { TINT } else { WHITE });
            self.badge(
                x + 17,
                y + 28,
                38,
                icon,
                if i % 4 < 2 { TINT } else { 0xeef3fa },
                if i % 4 < 2 { VIOLET } else { MINT },
            );
            self.t(title, x + 68, y + 20, 240, 27, 15, TITLE, true);
            self.t(notes[i], x + 68, y + 48, 246, 24, 12, MUTED, false);
            self.text(
                "\u{e8a7}",
                x + 291,
                y + 17,
                24,
                29,
                13,
                if over { VIOLET } else { MUTED },
                400,
                1,
            );
        }
    }
    fn settings(&self) {
        self.card(209, 79, 674, 413, 16, WHITE);
        let o = self.a.prefs.opt;
        let settings = [
            (
                "随 Windows 登录启动",
                "只在托盘启动，有需要时再打开主窗口。",
                self.a.prefs.startup,
            ),
            (
                "桌面龙娘抱球",
                "滚轮缩放，关闭后切换为经典球。关掉左下角「桌面悬浮」只保留托盘图标。",
                o.dragon,
            ),
            (
                "经典球显示网速",
                "白龙娘模式下，鼠标悬停可查看上传和下载速度。",
                o.speed,
            ),
            (
                "靠近屏幕边缘时吸附",
                "拖到任务栏上方松手，小球会贴边停靠。",
                o.snap,
            ),
            (
                "全屏时隐藏",
                "游戏或视频占满屏幕时，暂停显示加速球。",
                o.hide_full,
            ),
        ];
        for (i, (label, hint, on)) in settings.into_iter().enumerate() {
            let y = 107 + i as i32 * 62;
            self.t(label, 231, y, 575, 26, 15, TITLE, true);
            self.t(hint, 231, y + 25, 574, 24, 12, MUTED, false);
            self.switch(819, y + 14, on, i);
        }
        self.t("加速球透明度", 231, 416, 232, 28, 15, TITLE, true);
        self.shape(508, 428, 285, 4, 0, 0xd4d4d4);
        self.shape(509, 429, 283, 2, 0, 0xe7eaea);
        let dx = ((o.opacity.clamp(45, 100) - 45) * 284 + 27) / 55;
        let active = self.a.hover == Some(Action::Slider) || self.a.press == Some(Action::Slider);
        self.shape(
            503 + dx,
            421,
            11,
            18,
            0,
            if active { VIOLET } else { 0xaaaaaa },
        );
        self.shape(
            504 + dx,
            422,
            9,
            16,
            0,
            if active { TINT } else { 0xefefef },
        );
        self.text(
            &format!("{}%", o.opacity),
            807,
            416,
            54,
            28,
            13,
            MUTED,
            400,
            2,
        );
        self.t(
            "好能吃的大肥龙     ·     本地运行",
            210,
            499,
            404,
            28,
            13,
            TITLE,
            true,
        );
        self.t(
            "悬停可选程序，双击加速。右键可切换内嵌显示、像素龙娘与数字球。",
            210,
            528,
            410,
            24,
            12,
            MUTED,
            false,
        );
        self.button(Action::Reset, "", "重置球位置", 625, 513, 98, false, true);
        self.button(
            Action::Quit,
            "",
            "退出好能吃的大肥龙",
            729,
            513,
            154,
            false,
            true,
        );
    }
    fn traffic(&self) {
        let a = self.a;
        let data = &a.traffic;
        self.card(209, 79, 674, 136, 16, WHITE);
        self.round_clip(210, 80, 672, 134, 15, || {
            for i in 0..96 {
                self.shape(210 + i * 7, 80, 7, 134, 0, mixed(WHITE, 0xf0eeff, i, 95));
            }
        });
        self.shape(653, 93, 210, 32, 10, 0xe8e5f6);
        for (i, title) in ["今天", "本月", "累计"].into_iter().enumerate() {
            let x = 656 + 68 * i as i32;
            let on = a.period == i;
            if on || a.hover == Some(Action::Period(i)) {
                self.shape(x, 96, 68, 26, 9, if on { WHITE } else { PAPER });
            }
            self.text(
                title,
                x,
                96,
                68,
                26,
                12,
                if on { VIOLET } else { MUTED },
                if on { 600 } else { 400 },
                1,
            );
        }
        let color = if data.save_error {
            AMBER
        } else if data.online {
            MINT
        } else {
            MUTED
        };
        self.shape(231, 106, 7, 7, 4, color);
        self.t(
            if data.save_error {
                "统计未保存"
            } else if data.online {
                "统计中"
            } else {
                "等待 Clash"
            },
            245,
            96,
            392,
            25,
            12,
            color,
            true,
        );
        let total = data.down.saturating_add(data.up);
        let metric = [total, data.down, data.up];
        let colors = [TITLE, 0x6447ce, 0x087c77];
        for (i, title) in ["合计", "↓  下载", "↑  上传"].into_iter().enumerate() {
            let x = 231 + 216 * i as i32;
            let col = colors[i];
            if i > 0 {
                self.shape(x - 21, 140, 1, 51, 0, 0xe0ddf2);
            }
            self.t(title, x, 133, 196, 25, 13, col, true);
            let label = if data.since.is_empty() && data.rows.is_empty() && !data.online {
                "—".into()
            } else {
                bytes(metric[i])
            };
            self.t(&label, x, 156, 198, 39, 25, col, true);
        }
        self.card(209, 229, 674, 300, 16, WHITE);
        let n = data.rows.len();
        self.t(
            &if n == 0 {
                "节点".into()
            } else {
                format!("节点  {n}")
            },
            231,
            238,
            258,
            28,
            12,
            MUTED,
            true,
        );
        for (t, x, w) in [("下载", 502, 121), ("上传", 623, 121), ("合计", 744, 117)] {
            self.text(t, x, 238, w, 28, 12, MUTED, 600, 2);
        }
        self.shape(231, 273, 630, 1, 0, 0xeeedf6);
        if n == 0 {
            self.text(
                if data.online {
                    "这段时间还没有记录到节点流量"
                } else {
                    "等待 Clash 返回流量记录"
                },
                231,
                371,
                630,
                38,
                13,
                MUTED,
                400,
                1,
            );
        }
        for (i, r) in data.rows.iter().skip(a.model.top).take(5).enumerate() {
            let y = 275 + 48 * i as i32;
            self.t(
                &r.name.replace(['\r', '\n', '\t'], " "),
                231,
                y + 5,
                262,
                28,
                14,
                TITLE,
                false,
            );
            let sum = r.down.saturating_add(r.up);
            for (c, x, w, v) in [
                (1, 505, 118, r.down),
                (2, 626, 118, r.up),
                (0, 747, 114, sum),
            ] {
                let txt = if sum > 0 { bytes(v) } else { "—".into() };
                self.text(
                    &txt,
                    x,
                    y + 8,
                    w,
                    29,
                    13,
                    if sum > 0 { colors[c] } else { MUTED },
                    if c == 0 { 600 } else { 400 },
                    2,
                );
            }
            self.shape(231, y + 34, 239, 3, 1, 0xefedf9);
            if sum > 0 {
                let end = (239. * sum as f64 / total.max(1) as f64).round().max(1.) as i32;
                for dx in (0..end).step_by(4) {
                    self.shape(
                        231 + dx,
                        y + 34,
                        4.min(end - dx),
                        3,
                        0,
                        mixed(0x9a80ff, 0x6849e6, dx, end),
                    );
                }
            }
            self.shape(231, y + 47, 630, 1, 0, 0xeeedf6);
        }
        self.rail();
        let stamp = if data.since.is_empty() && data.last.is_empty() {
            String::new()
        } else {
            format!(
                "开始记录于 {}     ·     最近采样 {}{}",
                data.since,
                data.last,
                if data.online {
                    ""
                } else {
                    "     ·     离线期间只显示已有记录"
                }
            )
        };
        self.t(&stamp, 213, 535, 666, 21, 12, MUTED, false);
        self.t(
            "合计 = 下载 + 上传。每条连接只记一次出口节点，排除直连、策略组和内部转发。",
            213,
            553,
            666,
            21,
            12,
            MUTED,
            false,
        );
        self.t(
            "「—」表示本期未记录到用量。只统计大肥龙运行期间读到的字节，短连接和尾包可能漏计。",
            213,
            570,
            666,
            21,
            12,
            MUTED,
            false,
        );
        if let Some(Action::Bytes(row, col)) = a.hover {
            let label = if row == usize::MAX {
                format!("{} 字节", metric[col])
            } else if let Some(r) = data.rows.get(row) {
                if col == 3 {
                    r.name.clone()
                } else {
                    format!("{} 字节", [r.down.saturating_add(r.up), r.down, r.up][col])
                }
            } else {
                return;
            };
            let x = if row == usize::MAX {
                231 + 216 * col as i32
            } else {
                [662, 428, 550, 231][col]
            };
            let y = if row == usize::MAX {
                198
            } else {
                307 + 48 * row.saturating_sub(a.model.top).min(4) as i32
            };
            let w = if col == 3 { 560 } else { 207 };
            self.shape(x, y, w, 30, 7, 0x30295c);
            self.t(&label, x + 10, y, w - 20, 30, 13, WHITE, false);
        }
    }
    fn chart(&self, x: i32, y: i32, index: usize, color: u32) {
        self.shape(x, y + 19, 286, 1, 0, 0xf0eff8);
        self.shape(x, y + 38, 286, 1, 0, 0xf0eff8);
        let data = &self.a.history[index];
        if data.is_empty() {
            return;
        }
        let y_at = |col: i32| {
            let pos = col * (data.len() as i32 - 1);
            let i = (pos / 285) as usize;
            let k = pos % 285;
            let a = data[i] as i32;
            let b = data[(i + 1).min(data.len() - 1)] as i32;
            (56 - (56 * (a * (285 - k) + b * k) + 14250) / 28500).clamp(0, 56)
        };
        // Horizontal runs avoid a GDI object for each pixel of the translucent fill.
        let mut left = 0;
        while left < 286 {
            let t = y_at(left);
            let mut r = left + 1;
            while r < 286 && y_at(r) == t {
                r += 1;
            }
            let next = if r < 286 { y_at(r) } else { t };
            for j in (t + 2..59).step_by(3) {
                self.shape(
                    x + left,
                    y + j,
                    r - left,
                    3.min(59 - j),
                    0,
                    mixed(WHITE, color, 2 + 23 * (59 - j) / (59 - t), 100),
                );
            }
            self.shape(x + left, y + t, r - left, 2, 0, color);
            if (next - t).abs() > 1 {
                self.shape(
                    x + r - 1,
                    y + t.min(next),
                    1,
                    (t - next).abs() + 2,
                    0,
                    color,
                );
            }
            left = r;
        }
        self.shape(x, y + 58, 286, 1, 0, color);
    }
    fn round_clip(&self, x: i32, y: i32, w: i32, h: i32, r: i32, draw: impl FnOnce()) {
        let p = |n| px(n, self.a.dpi);
        unsafe {
            let saved = SaveDC(self.dc);
            let region =
                CreateRoundRectRgn(p(x), p(y), p(x + w) + 1, p(y + h) + 1, p(2 * r), p(2 * r));
            if saved != 0 && region != 0 {
                SelectClipRgn(self.dc, region);
            }
            draw();
            if saved != 0 {
                RestoreDC(self.dc, saved);
            }
            if region != 0 {
                DeleteObject(region);
            }
        }
    }
    fn overview(&self) {
        let a = self.a;
        let m = &a.ram;
        let d = &a.readings;
        let p = |n| px(n, a.dpi);
        self.round_clip(209, 79, 674, 170, 17, || {
            self.art("hero", 209, 79, 674, 170)
        });
        crate::art::pet(self.dc, p(674), p(87), p(154), 0, 0, m.load);
        self.t("内存占用", 233, 96, 225, 24, 14, 0xe2dcff, true);
        self.t(&format!("{}%", m.load), 231, 114, 139, 62, 45, WHITE, true);
        self.shape(
            370,
            131,
            101,
            34,
            10,
            if a.hover == Some(Action::OverviewBoost) {
                TINT
            } else {
                WHITE
            },
        );
        self.text("一键加速   ›", 370, 131, 101, 34, 13, 0x4b37a4, 600, 1);
        self.shape(234, 184, 252, 7, 4, 0x615988);
        let n = (252 * m.load.min(100) as i32 + 50) / 100;
        if n > 0 {
            self.shape(234, 184, n, 7, 4, 0xb498ff);
            for j in (3..n - 3).step_by(3) {
                self.shape(
                    234 + j,
                    184,
                    3.min(n - 3 - j),
                    7,
                    0,
                    mixed(0xb498ff, 0x87ffe6, j, n),
                );
            }
            if n > 7 {
                self.shape(234 + n - 7, 184, 7, 7, 4, 0x87ffe6);
            }
        }
        let report = if m.total == 0 {
            "正在读取内存".into()
        } else {
            format!(
                "已用 {:.1} GB   /   共 {:.1} GB",
                m.total.saturating_sub(m.free) as f64 / 1073741824.,
                m.total as f64 / 1073741824.
            )
        };
        self.t(&report, 233, 202, 352, 26, 13, 0xf2f0ff, false);
        for i in 0..2 {
            let x = 209 + 345 * i as i32;
            let cpu = i == 0;
            let tint = if cpu { VIOLET } else { MINT };
            self.card(x, 265, 329, 224, 16, WHITE);
            self.badge(
                x + 21,
                286,
                34,
                if cpu { "\u{e950}" } else { "\u{e7f4}" },
                if cpu { 0xf0ecff } else { 0xe4f8f4 },
                tint,
            );
            self.t(
                if cpu { "处理器" } else { "显卡" },
                x + 65,
                288,
                130,
                27,
                15,
                TITLE,
                true,
            );
            let value = if cpu { format!("{}%", a.cpu) } else { d.pct() };
            self.text(&value, x + 208, 283, 99, 41, 24, tint, 600, 2);
            let name = if cpu {
                d.cpu
                    .replace("(R)", "")
                    .replace("(TM)", "")
                    .replace(" CPU", "")
                    .split('@')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string()
            } else {
                d.gpu.clone()
            };
            self.t(
                if name.is_empty() {
                    if cpu {
                        "正在读取处理器"
                    } else {
                        "未读取到 NVIDIA 显卡"
                    }
                } else {
                    &name
                },
                x + 21,
                331,
                286,
                25,
                13,
                MUTED,
                false,
            );
            self.chart(x + 21, 365, i, if cpu { 0x7250df } else { 0x119e95 });
            let detail = if cpu {
                d.cpu_detail()
            } else if d.vram.is_empty() {
                "暂时没有显存数据".into()
            } else if d.temp.is_empty() {
                d.vram.clone()
            } else {
                format!("{}     ·     {}", d.vram, d.temp)
            };
            self.t(&detail, x + 21, 437, 295, 26, 12, MUTED, false);
        }
        self.card(209, 505, 674, 84, 16, WHITE);
        self.badge(228, 528, 40, "\u{e774}", 0xe2f4f6, 0x287b91);
        self.t("实时网速", 280, 523, 130, 25, 14, TITLE, true);
        self.t(
            if d.nic.is_empty() {
                "暂无活动网卡"
            } else {
                &d.nic
            },
            280,
            546,
            145,
            23,
            12,
            MUTED,
            false,
        );
        for (x, name, tint, v) in [
            (439, "↓  下载", VIOLET, &d.down),
            (601, "↑  上传", MINT, &d.up),
        ] {
            self.t(name, x, 519, 145, 25, 12, tint, true);
            self.t(
                if v.is_empty() { "—" } else { v },
                x,
                541,
                167,
                31,
                18,
                TITLE,
                true,
            );
        }
        self.button(Action::Tab(2), "", "断网急救", 780, 530, 84, false, true);
    }
}
pub(super) unsafe fn paint(a: &State, dc: H) {
    let (w, h) = (px(W, a.dpi), px(HEIGHT, a.dpi));
    let back = CreateCompatibleDC(dc);
    if back == 0 {
        return;
    }
    let bmp = CreateCompatibleBitmap(dc, w, h);
    if bmp == 0 {
        DeleteDC(back);
        return;
    }
    let old = SelectObject(back, bmp);
    SetBkMode(back, 1);
    let c = Canvas { a, dc: back };
    c.frame();
    match a.page {
        0 | 1 => c.list(),
        2 => c.network(),
        3 => c.tools(),
        4 => c.overview(),
        5 => c.settings(),
        6 => c.traffic(),
        _ => (),
    }
    if let Some((_, s)) = &a.toast {
        c.shape(345, 536, 402, 44, 11, 0x2d2656);
        c.text(s, 350, 536, 392, 44, 13, WHITE, 600, 1);
    }
    BitBlt(dc, 0, 0, w, h, back, 0, 0, 0x00cc0020);
    SelectObject(back, old);
    DeleteObject(bmp);
    DeleteDC(back);
}
