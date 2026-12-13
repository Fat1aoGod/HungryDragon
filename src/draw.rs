use crate::{icon, traffic, win::*, App};
use std::ptr;
pub const W: i32 = 380;
pub const HGT: i32 = 540;
pub const TOP: i32 = 266;
pub const ROW: i32 = 33;
pub const N: usize = 5;
const WHITE: u32 = 0xffffff;
const INK: u32 = 0x252440;
const DIM: u32 = 0x55536e;
const VIOLET: u32 = 0x604be4;
const MINT: u32 = 0x13786f;
use crate::{art, Page::*};
pub fn size(m: u64) -> String {
    if m >= 1024 {
        format!("{:.2} GB", m as f64 / 1024.)
    } else {
        format!("{} MB", m)
    }
}
pub fn signed(m: i64) -> String {
    format!(
        "{}{}",
        if m < 0 { "−" } else { "+" },
        size(m.unsigned_abs())
    )
}
fn bytes(n: u64) -> String {
    let mut d = n as f64;
    let mut i = 0;
    while d >= 1024. && i < 4 {
        d /= 1024.;
        i += 1;
    }
    format!("{:.1} {}", d, ["B", "KB", "MB", "GB", "TB"][i])
}
fn mix(a: u32, b: u32, f: i32) -> u32 {
    let g = f.clamp(0, 256) as u32;
    let k = |s: u32| ((((a >> s) & 255) * (256 - g) + ((b >> s) & 255) * g) >> 8) << s;
    k(16) | k(8) | k(0)
}
// Scanline at the pixel centre, with partial coverage for the two edge pixels.
fn arc_edge(r: i32, d: i32) -> (i32, i32) {
    if d <= 0 {
        return (0, 0);
    }
    let distance = d as f32 - 0.5;
    let cut = r as f32 - ((r * r) as f32 - distance * distance).max(0.).sqrt();
    let edge = cut.ceil() as i32;
    (edge, ((edge as f32 - cut) * 256.).round() as i32)
}
pub struct Surface {
    dc: H,
    bmp: H,
    orig: H,
    bits: *mut u32,
    width: i32,
    height: i32,
    dpi: i32,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.orig);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
pub fn px(k: i32, dpi: i32) -> i32 {
    (k * dpi + 48) / 96
}
impl Surface {
    pub fn new(dpi: i32) -> Option<Self> {
        Self::with_size(dpi, false)
    }
    pub fn with_size(dpi: i32, compact: bool) -> Option<Self> {
        unsafe {
            let width = px(if compact { 338 } else { W }, dpi);
            let height = px(if compact { 154 } else { HGT }, dpi);
            let dc = CreateCompatibleDC(0);
            if dc == 0 {
                return None;
            }
            let mut bits = ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &icon::DibHeader::panel(width, height),
                0,
                &mut bits,
                0,
                0,
            );
            if bmp == 0 || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let orig = SelectObject(dc, bmp);
            SetBkMode(dc, 1);
            Some(Self {
                dc,
                bmp,
                orig,
                bits,
                width,
                height,
                dpi,
            })
        }
    }
    fn blend(&self, x: i32, y: i32, color: u32, coverage: i32) {
        if (0..self.width).contains(&x) && (0..self.height).contains(&y) {
            unsafe {
                let p = self.bits.add((y * self.width + x) as usize);
                *p = mix(*p, color, coverage);
            }
        }
    }
    fn shape(&self, x: i32, y: i32, w: i32, h: i32, r: i32, color: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let f = |n| px(n, self.dpi);
        let x = f(x);
        let y = f(y);
        let w = f(w);
        let h = f(h);
        let r = f(r).min(w / 2).min(h / 2);
        // GDI may still have queued text against the same surface.
        unsafe {
            GdiFlush();
        }
        for j in 0..h {
            if !(0..self.height).contains(&(y + j)) {
                continue;
            }
            let dy = (r - j).max(j + 1 + r - h).max(0);
            let (edge, coverage) = arc_edge(r, dy);
            if coverage > 0 {
                for col in [x + edge - 1, x + w - edge] {
                    self.blend(col, y + j, color, coverage);
                }
            }
            let l = (x + edge).max(0);
            let right = (x + w - edge).min(self.width);
            if right > l {
                unsafe {
                    std::slice::from_raw_parts_mut(
                        self.bits.offset(((y + j) * self.width + l) as isize),
                        (right - l) as usize,
                    )
                    .fill(color)
                }
            }
        }
    }
    fn text(
        &self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        t: &str,
        sz: i32,
        bold: bool,
        c: u32,
        align: u32,
    ) {
        let p = |n| px(n, self.dpi);
        let mut r = Rect {
            l: p(x),
            t: p(y),
            r: p(x + w),
            b: p(y + h),
        };
        if crate::lettering::paint(self.dc, r, t, p(sz), if bold { 600 } else { 400 }, c, align) {
            return;
        }
        let v = wide(t);
        unsafe {
            let font = CreateFontW(
                -p(sz),
                0,
                0,
                0,
                if bold && sz >= 14 { 600 } else { 400 },
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide(
                    if t.starts_with(|c: char| ('\u{e000}'..='\u{f8ff}').contains(&c)) {
                        "Segoe MDL2 Assets"
                    } else if t.is_ascii() && sz >= 15 {
                        if bold {
                            "Segoe UI Semibold"
                        } else {
                            "Segoe UI"
                        }
                    } else {
                        "Microsoft YaHei UI"
                    },
                )
                .as_ptr(),
            );
            let old = SelectObject(self.dc, font);
            SetTextColor(self.dc, ((c & 255) << 16) | (c & 0x00ff00) | (c >> 16));
            DrawTextW(
                self.dc,
                v.as_ptr(),
                (v.len() - 1) as i32,
                &mut r,
                0x8000 | 0x800 | 0x20 | 4 | align,
            );
            SelectObject(self.dc, old);
            DeleteObject(font);
        }
    }

    fn gradient(&self, x: i32, y: i32, w: i32, h: i32, r: i32, c0: u32, c1: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let p = |n| px(n, self.dpi);
        let (x, y, w, h) = (p(x), p(y), p(w), p(h));
        let r = p(r).min(w / 2).min(h / 2);
        unsafe {
            GdiFlush();
        }
        for i in 0..w {
            let dx = (r - i).max(i + 1 + r - w).max(0);
            let (edge, coverage) = arc_edge(r, dx);
            if x + i < 0 || x + i >= self.width {
                continue;
            }
            let c = mix(c0, c1, (i * 256) / w);
            if coverage > 0 {
                self.blend(x + i, y + edge - 1, c, coverage);
                self.blend(x + i, y + h - edge, c, coverage);
            }
            for j in (y + edge).max(0)..(y + h - edge).min(self.height) {
                unsafe {
                    *self.bits.add((j * self.width + x + i) as usize) = c;
                }
            }
        }
    }
    fn paper(&self, x: i32, y: i32, w: i32, h: i32) {
        for i in 0..h {
            self.shape(x, y + i, w, 2, 0, mix(0xf5f3ff, 0xfdfcff, 256 * i / h));
        }
    }
    fn button(&self, x: i32, y: i32, w: i32, h: i32, t: &str, active: bool) {
        if active {
            self.gradient(x, y, w, h, 10, 0x7659f5, 0x5343ca);
        } else {
            self.shape(x, y, w, h, 9, 0xe4e0f6);
            self.shape(x + 1, y + 1, w - 2, h - 2, 8, WHITE);
        }
        self.text(
            x + 2,
            y,
            w - 4,
            h,
            t,
            14,
            active,
            if active { WHITE } else { INK },
            1,
        );
    }
    fn check(&self, x: i32, y: i32, on: bool) {
        self.shape(x, y, 16, 16, 5, if on { VIOLET } else { 0xc5bfdf });
        if on {
            self.text(x, y, 16, 16, "\u{e73e}", 12, true, WHITE, 1)
        } else {
            self.shape(x + 1, y + 1, 14, 14, 4, WHITE)
        }
    }
    fn rail(&self, top: i32, len: i32, first: usize, total: usize, n: usize) {
        if total <= n {
            return;
        }
        let h = (len * n as i32 / total as i32).max(21);
        self.shape(
            355,
            top + (len - h) * first.min(total - n) as i32 / (total - n) as i32,
            4,
            h,
            2,
            0xc7c1e9,
        );
    }
    fn header(&self, a: &App) {
        let m = a.mem;
        let p = |i| px(i, self.dpi);
        art::blit(self.dc, "sky", 0, 0, p(W), p(164));
        self.text(19, 7, 20, 31, "✦", 17, true, 0xc1b7ff, 0);
        self.text(41, 7, 208, 31, "好能吃的大肥龙", 15, true, WHITE, 0);
        for (i, t) in ["\u{e81c}", "\u{e90f}", "\u{e8bb}"].iter().enumerate() {
            let x = 270 + i as i32 * 34;
            self.shape(
                x,
                9,
                29,
                28,
                9,
                if i == 0 && !a.has_history() {
                    0x514a82
                } else {
                    0x645b9f
                },
            );
            self.text(
                x,
                9,
                29,
                28,
                t,
                15,
                false,
                if i == 0 && !a.has_history() {
                    0xb5aed2
                } else {
                    WHITE
                },
                1,
            );
        }
        self.text(22, 43, 174, 25, "内存占用", 12, false, 0xded9ff, 0);
        self.text(20, 57, 104, 57, &format!("{}%", m.load), 39, true, WHITE, 0);
        self.text(
            if m.load == 100 { 129 } else { 105 },
            79,
            112,
            28,
            &format!(
                "{:.1} / {:.1} GB",
                m.total.saturating_sub(m.free) as f64 / 1073741824.,
                m.total as f64 / 1073741824.
            ),
            12,
            false,
            0xeee9ff,
            0,
        );
        self.shape(23, 115, 176, 6, 3, 0x5d5685);
        self.gradient(
            23,
            115,
            (176 * m.load / 100) as i32,
            6,
            3,
            0xae97ff,
            0x78ffe3,
        );
        self.text(
            22,
            125,
            132,
            25,
            &format!("还可用 {:.1} GB", m.free as f64 / 1073741824.),
            12,
            false,
            0xdcd9ff,
            0,
        );
        self.text(
            146,
            125,
            97,
            25,
            &format!("↓ {}", a.metrics.down),
            12,
            false,
            0xded9ff,
            0,
        );
        art::pet(self.dc, p(226), p(34), p(131), a.mode, a.phase, m.load);
        self.paper(0, 164, 380, 58);
        for (i, (t, icon, c, v)) in [
            ("CPU", "\u{e950}", 0x674fcf, format!("{}%", a.cpu)),
            ("GPU", "\u{e7f4}", 0x526eda, a.metrics.pct()),
            (
                "显卡温度",
                "\u{e9ca}",
                0xdb7250,
                if a.metrics.temp.is_empty() {
                    "—".into()
                } else {
                    a.metrics.temp.clone()
                },
            ),
            (
                "系统盘",
                "\u{eda2}",
                0x178f96,
                a.disk
                    .map(|v| format!("{v}%"))
                    .unwrap_or_else(|| "—".into()),
            ),
        ]
        .iter()
        .enumerate()
        {
            let x = 11 + 91 * i as i32;
            if i > 0 {
                self.shape(x, 179, 1, 27, 0, 0xe8e5f4)
            }
            let dx = [25, 25, 15, 18][i];
            self.text(x + dx, 169, 14, 21, icon, 12, false, *c, 0);
            self.text(x + dx + 16, 169, 55, 21, t, 12, false, DIM, 0);
            self.text(x, 188, 89, 26, v, 17, true, INK, 1);
        }
        self.shape(21, 260, 338, 1, 0, 0xeceaf6);
        for (i, (t, k)) in [
            ("后台应用", Memory),
            ("网络状态", Network),
            ("节点流量", Traffic),
            ("可选关闭", Exits),
        ]
        .iter()
        .enumerate()
        {
            let x = 18 + i as i32 * 92;
            let on = *k == a.page || a.page == History && *k == Memory;
            self.text(x, 225, 67, 33, t, 14, on, if on { VIOLET } else { DIM }, 1);
            if on {
                self.shape(x + 6, 258, 54, 3, 1, VIOLET)
            }
        }
    }
    fn receipt(&self, a: &App) {
        let p = |n| px(n, self.dpi);
        let (b, e) = a.bounds;
        art::blit(self.dc, "receipt", 0, 0, p(338), p(110));
        art::pet(self.dc, p(208), p(6), p(105), a.mode, a.phase, a.mem.load);
        self.shape(18, 13, 18, 18, 9, 0x91f3ec);
        self.text(
            18,
            13,
            18,
            18,
            if a.working { "\u{e945}" } else { "\u{e73e}" },
            12,
            true,
            INK,
            1,
        );
        self.text(
            43,
            8,
            170,
            27,
            &format!(
                "{}   ·   {}",
                if a.working {
                    "正在加速"
                } else {
                    "加速完成"
                },
                a.action_title
            ),
            13,
            true,
            WHITE,
            0,
        );
        self.text(305, 5, 27, 27, "\u{e8bb}", 14, false, WHITE, 1);
        let value = if a.working {
            "大肥龙开饭啦".to_string()
        } else if b >= 0 && e >= 0 {
            signed(e - b)
        } else {
            "本次未执行".into()
        };
        self.text(
            16,
            31,
            201,
            42,
            &value,
            if value.is_ascii() { 31 } else { 24 },
            true,
            0x93f8e8,
            0,
        );
        let sub = if a.working {
            a.progress.clone()
        } else if b >= 0 && e >= 0 {
            format!(
                "整机可用  {:.2} → {:.2} GB",
                b as f64 / 1024.,
                e as f64 / 1024.
            )
        } else {
            a.summary.clone()
        };
        self.text(18, 76, 191, 24, &sub, 12, false, 0xf4f0ff, 0);
        self.text(
            17,
            113,
            239,
            37,
            if a.working {
                "正在核对活跃程序和前台窗口"
            } else {
                &a.detail
            },
            12,
            false,
            DIM,
            0,
        );
        if a.working {
            self.gradient(
                -65 + 25 * a.phase as i32,
                107,
                135,
                3,
                0,
                0xdfb7ff,
                0x80ffee,
            );
            self.text(
                247,
                115,
                70,
                32,
                &format!("{:.1} 秒", a.job.elapsed().as_secs_f32()),
                12,
                true,
                VIOLET,
                2,
            );
        } else {
            self.shape(259, 115, 66, 32, 9, 0xeeebff);
            self.text(259, 115, 66, 32, "明细  ›", 13, true, VIOLET, 1);
        }
    }
    fn memory(&self, a: &App) {
        let rows = a.layout();
        if a.page == History {
            self.text(22, 265, 206, 24, "加速记录", 13, true, DIM, 0);
            self.text(226, 265, 119, 24, "点击时钟返回", 12, true, VIOLET, 2);
            let lines = a.lines();
            for (i, s) in lines.iter().skip(a.start).take(6).enumerate() {
                self.text(22, 291 + i as i32 * 23, 328, 22, s, 12, false, INK, 0);
            }
            self.rail(266, 164, a.start, lines.len(), 6);
        } else {
            if rows.is_empty() {
                self.text(
                    21,
                    307,
                    336,
                    39,
                    if a.scanning {
                        "正在检查后台…"
                    } else {
                        "暂时没有可处理的后台"
                    },
                    14,
                    true,
                    DIM,
                    1,
                );
            }
            for (i, (j, title, mb)) in rows.iter().skip(a.start).take(N).enumerate() {
                let y = TOP + i as i32 * ROW;
                let Some(j) = *j else {
                    self.text(22, y - 4, 231, 31, title, 13, true, DIM, 0);
                    self.text(
                        251,
                        y - 4,
                        90,
                        31,
                        &if title.contains("含共享") {
                            "仅查看".into()
                        } else {
                            size(*mb)
                        },
                        12,
                        true,
                        VIOLET,
                        2,
                    );
                    continue;
                };
                let (name, mb, checked, _) = &a.rows[j];
                let c = a.items.get(j);
                let path = c.map(|v| v.icon_path.as_str()).unwrap_or("");
                let badge =
                    c.map(|v| v.badge.as_str())
                        .unwrap_or(if j < 3 { "优先" } else { "组件" });
                let view = c.is_some_and(|v| v.view_only);
                if a.hover == i as i32 {
                    self.shape(15, y, 334, 31, 7, 0xf5f3ff);
                }
                let p = |i| px(i, self.dpi);
                if path.is_empty()
                    || !crate::boost::paint_icon(self.dc, path, p(23), p(y + 6), p(17))
                {
                    self.shape(23, y + 6, 17, 17, 4, 0xeeeaff);
                    self.text(
                        23,
                        y + 5,
                        17,
                        19,
                        &name.chars().next().unwrap_or('·').to_string(),
                        11,
                        true,
                        VIOLET,
                        1,
                    );
                }
                self.text(
                    49,
                    y,
                    130,
                    31,
                    name,
                    13,
                    !view,
                    if view { DIM } else { INK },
                    0,
                );
                if !badge.is_empty() && !view {
                    let (bg, fg) = match badge {
                        "可关闭" => (0xffefdb, 0x995422),
                        "组件" | "自动发现" => (0xe1f7f1, MINT),
                        "启动中" => (0xf1f0f6, DIM),
                        _ => (0xeeeaff, VIOLET),
                    };
                    let w = if badge.chars().count() <= 2 { 33 } else { 53 };
                    self.shape(183, y + 7, w, 17, 5, bg);
                    self.text(183, y + 5, w, 21, badge, 11, false, fg, 1);
                }
                self.text(
                    240,
                    y,
                    if view { 99 } else { 73 },
                    31,
                    &size(*mb),
                    12,
                    false,
                    DIM,
                    2,
                );
                if !view {
                    self.check(325, y + 7, *checked)
                }
            }
            self.rail(266, 164, a.start, rows.len(), N);
        }
        self.paper(0, 437, 380, 103);
        self.shape(0, 437, 380, 1, 0, 0xe9e6f6);
        let count = a.rows.iter().filter(|r| r.2).count();
        let total = a.rows.iter().filter(|r| r.2).map(|r| r.1).sum();
        let mode = a.prefs.mode;
        let first = if a.page == History && a.history.is_empty() {
            "自动回收仅处理勾选的空闲后台".to_string()
        } else if a.page == History {
            a.detail.clone()
        } else {
            format!(
                "已选 {count} 项  ·  当前占用 {}  ·  {}",
                size(total),
                if mode == crate::Mode::Normal {
                    "按勾选处理"
                } else {
                    "不关程序"
                }
            )
        };
        let note = if a.page == History && a.history.is_empty() {
            "右键小龙可切换自动回收。"
        } else if a.page == History {
            a.summary.as_str()
        } else {
            match mode {
                crate::Mode::Strong => "跳过前台和全屏应用。想退出组件，点「可选关闭」。",
                crate::Mode::Normal => "仅对勾选且空闲的「可关闭」项请求正常退出。",
                crate::Mode::Game => "保留聊天、游戏和 AI 工具，不主动请求写回。",
            }
        };
        self.text(22, 442, 343, 19, &first, 12, false, DIM, 0);
        self.text(22, 460, 343, 19, note, 12, false, DIM, 0);
        self.shape(19, 484, 164, 40, 11, 0xe7e5f3);
        for (i, m) in crate::prefs::MODES.iter().enumerate() {
            let x = 22 + 53 * i as i32;
            if *m == mode {
                self.shape(x, 487, 52, 34, 8, WHITE);
            }
            self.text(
                x,
                487,
                52,
                34,
                crate::prefs::label(*m),
                14,
                *m == mode,
                if *m == mode { VIOLET } else { DIM },
                1,
            );
        }
        let now = std::time::Instant::now();
        let txt = if a.unlock > now {
            format!("{} 秒后可加速", (a.unlock - now).as_secs() + 1)
        } else {
            "一键加速".into()
        };
        self.button(194, 484, 166, 40, &txt, true);
    }

    fn network(&self, a: &App) {
        let v = &a.metrics;
        for (i, (title, n, c)) in [("↓    下载", &v.down, VIOLET), ("↑    上传", &v.up, MINT)]
            .iter()
            .enumerate()
        {
            let x = 21 + i as i32 * 177;
            self.text(x, 275, 157, 23, title, 12, true, *c, 0);
            self.text(x, 298, 157, 29, n, 20, true, INK, 0);
            let ticks = a
                .trace
                .iter()
                .map(|&(rx, tx)| if i == 0 { rx } else { tx })
                .collect::<Vec<_>>();
            let max = ticks.iter().copied().fold(1f64, f64::max);
            let mut prev = None;
            for u in 0..157 {
                let z = (ticks.len().saturating_sub(1)) as f64 * u as f64 / 156.;
                let j = z as usize;
                let first = ticks.get(j).copied().unwrap_or(0.);
                let next = ticks.get(j + 1).copied().unwrap_or(first);
                let y = ((first + (next - first) * z.fract()) * 42. / max).round() as i32;
                self.shape(x + u, 373 - y, 2, y + 2, 0, mix(WHITE, *c, 44));
                let from = prev.unwrap_or(y);
                self.shape(x + u, 373 - y.max(from), 2, 2 + (y - from).abs(), 0, *c);
                prev = Some(y);
            }
        }
        self.text(21, 381, 140, 28, "当前网卡", 12, false, DIM, 0);
        self.text(147, 381, 210, 28, &v.nic, 13, true, INK, 2);
        self.button(21, 424, 164, 37, "网络连接", false);
        self.button(195, 424, 164, 37, "代理设置", false);
        self.button(21, 479, 338, 43, "打开断网急救", true);
    }
    fn traffic(&self, a: &App, v: &traffic::View) {
        self.shape(21, 271, 159, 32, 9, 0xe7e5f3);
        for (i, name) in ["今天", "本月", "累计"].iter().enumerate() {
            let x = 24 + i as i32 * 52;
            let on = i == a.period;
            if on {
                self.shape(x, 274, 50, 26, 7, WHITE);
            }
            self.text(
                x,
                274,
                50,
                26,
                name,
                13,
                on,
                if on { VIOLET } else { DIM },
                1,
            )
        }
        self.text(
            195,
            271,
            166,
            30,
            if v.save_error {
                "●  记录未保存"
            } else if v.online {
                "●  统计中"
            } else {
                "等待 Clash Verge"
            },
            12,
            true,
            if v.save_error { 0xaf5235 } else { MINT },
            0,
        );
        for (i, (tag, n, c)) in [
            ("合计", v.up.saturating_add(v.down), INK),
            ("↓  下载", v.down, VIOLET),
            ("↑  上传", v.up, MINT),
        ]
        .iter()
        .enumerate()
        {
            let x = 21 + i as i32 * 114;
            self.text(x, 306, 110, 21, tag, 12, true, *c, 0);
            self.text(x, 325, 110, 23, &bytes(*n), 14, true, *c, 0);
        }
        let head = format!("节点  {}", v.rows.len());
        self.text(21, 352, 144, 25, &head, 12, true, DIM, 0);
        for (i, t) in ["下载", "上传", "合计"].iter().enumerate() {
            self.text(144 + i as i32 * 70, 352, 64, 25, t, 12, true, DIM, 2);
        }
        let max = v
            .rows
            .first()
            .map(|r| r.down.saturating_add(r.up))
            .unwrap_or(1)
            .max(1);
        let mut note = format!(
            "最近采样 {} · 短连接可能漏计",
            v.last.get(11..).unwrap_or("—")
        );
        for (i, r) in v.rows.iter().skip(a.start).take(4).enumerate() {
            let y = 375 + i as i32 * 26;
            self.shape(21, y, 332, 1, 0, 0xeeecf7);
            let used = r.down.saturating_add(r.up);
            if a.hover == i as i32 {
                self.shape(18, y + 1, 334, 24, 4, 0xf0edff);
                note = format!("{} 字节 · 点击看用量明细", used);
            }
            self.text(21, y + 1, 121, 21, &r.name, 12, false, INK, 0);
            self.shape(21, y + 24, 100, 2, 1, 0xece9ff);
            self.shape(
                21,
                y + 24,
                (100. * used as f64 / max as f64) as i32,
                2,
                1,
                VIOLET,
            );
            for (j, (val, c)) in [(r.down, VIOLET), (r.up, MINT), (used, INK)]
                .iter()
                .enumerate()
            {
                let s = if *val == 0 { "—".into() } else { bytes(*val) };
                self.text(144 + j as i32 * 70, y + 1, 64, 24, &s, 11, j == 2, *c, 2);
            }
        }
        if v.rows.is_empty() {
            self.text(21, 393, 336, 50, "没有已记录的节点用量", 13, false, DIM, 1);
        }
        self.rail(378, 100, a.start, v.rows.len(), 4);
        self.shape(20, 489, 337, 1, 0, 0xeae8f6);
        self.text(21, 493, 238, 36, &note, 11, false, DIM, 0);
        self.shape(262, 496, 97, 33, 9, 0xeeeaff);
        self.text(262, 496, 97, 33, "全部节点  ›", 13, true, VIOLET, 1);
    }
    fn exits(&self, a: &App, demo: bool) {
        let mut count = 0;
        let mut total = 0u64;
        for r in a.exits.iter().filter(|r| r.checked && r.ticket.is_some()) {
            count += 1;
            total = total.saturating_add(r.bytes);
        }
        for i in 0..3 {
            let y = 265 + i * 52;
            let example = [
                (
                    "搜狗 · 云组件",
                    "结束组件",
                    "可能暂停云候选或工具栏。输入法可能自动重启组件。",
                    100000000,
                ),
                (
                    "手机连接",
                    "请求退出",
                    "请求正常关闭最小化窗口，请先保存工作。",
                    76000000,
                ),
                (
                    "夸克 · 更新服务",
                    "停止服务",
                    "可能推迟桌面更新。仅在没有更新活动时停止。",
                    23800000,
                ),
            ];
            let (name, kind, note, n, checked) = if demo {
                let (t, k, m, n) = example[i as usize];
                (t, k, m, n, false)
            } else if let Some(r) = a.exits.get(a.start + i as usize) {
                (r.name.as_str(), r.kind, r.note, r.bytes, r.checked)
            } else {
                break;
            };
            let soft = kind == "请求退出";
            self.text(21, y + 1, 155, 23, name, 13, true, INK, 0);
            self.shape(
                178,
                y + 5,
                58,
                17,
                5,
                if soft { 0xe1f5f1 } else { 0xffefdd },
            );
            self.text(
                178,
                y + 3,
                58,
                20,
                kind,
                11,
                false,
                if soft { MINT } else { 0x9e5300 },
                1,
            );
            self.text(241, y + 1, 72, 22, &bytes(n), 11, false, DIM, 2);
            self.text(21, y + 24, 310, 24, note, 11, false, DIM, 0);
            self.check(336, y + 18, checked);
        }
        if !demo && a.exits.is_empty() {
            self.text(
                22,
                305,
                336,
                40,
                if a.exit_loading {
                    "正在检查可选关闭项…"
                } else {
                    "暂无可安全关闭的后台"
                },
                13,
                true,
                DIM,
                1,
            );
        }
        self.rail(268, 149, a.start, a.exits.len(), 3);
        self.paper(0, 437, 380, 103);
        let title = if count == 0 {
            "仅本次有效 · 默认全不选".into()
        } else {
            format!("已选 {count} 项   ·   {}", bytes(total))
        };
        self.text(21, 439, 330, 23, &title, 12, true, INK, 0);
        self.text(
            21,
            459,
            338,
            19,
            "强力回收沿用强力档勾选。双击小龙不会执行此页。",
            12,
            false,
            DIM,
            0,
        );
        self.button(21, 485, 153, 40, "只关所选", false);
        if count > 0 {
            self.button(186, 485, 174, 40, "关闭并强力回收", true)
        } else {
            self.shape(186, 485, 174, 40, 10, 0xb8aeee);
            self.text(186, 485, 174, 40, "关闭并强力回收", 14, true, WHITE, 1);
        }
    }
    pub fn render(&self, a: &App, demo: bool) {
        self.shape(0, 0, W, HGT, 0, WHITE);
        if a.compact {
            self.receipt(a)
        } else {
            self.header(a);
            match a.page {
                Memory | History => self.memory(a),
                Network => self.network(a),
                Exits => self.exits(a, demo),
                Traffic => {
                    let v = if demo {
                        traffic::View {
                            online: true,
                            up: 165000000,
                            down: 1700000000,
                            rows: vec![
                                traffic::Row {
                                    name: "演示节点 01".into(),
                                    down: 1120000000,
                                    up: 92100000,
                                },
                                traffic::Row {
                                    name: "演示节点 02".into(),
                                    down: 466000000,
                                    up: 61100000,
                                },
                                traffic::Row {
                                    name: "演示节点 03".into(),
                                    down: 114000000,
                                    up: 11800000,
                                },
                                traffic::Row {
                                    name: "演示节点 04".into(),
                                    down: 0,
                                    up: 0,
                                },
                            ],
                            ..Default::default()
                        }
                    } else {
                        traffic::view(a.period)
                    };
                    self.traffic(a, &v)
                }
            }
            if !a.notice.is_empty() && a.notice_until > std::time::Instant::now() {
                self.shape(17, 436, 346, 42, 8, 0x302957);
                self.text(22, 436, 336, 42, &a.notice, 12, true, WHITE, 1);
            }
        }
        unsafe {
            GdiFlush();
        }
    }
    pub fn show(&self, dc: H) {
        unsafe {
            BitBlt(dc, 0, 0, self.width, self.height, self.dc, 0, 0, 0xcc0020);
        }
    }
    pub fn save(&self, name: &str) -> std::io::Result<()> {
        let len = (self.width * self.height * 4) as u32;
        let mut b = b"BM".to_vec();
        for val in [
            len + 54,
            0,
            54,
            40,
            self.width as u32,
            (-self.height) as u32,
            0x200001,
            0,
            len,
            0,
            0,
            0,
            0,
        ] {
            b.extend_from_slice(&val.to_le_bytes());
        }
        unsafe {
            GdiFlush();
            b.extend_from_slice(std::slice::from_raw_parts(
                self.bits.cast::<u8>(),
                len as usize,
            ));
        }
        std::fs::write(name, b)
    }
}
