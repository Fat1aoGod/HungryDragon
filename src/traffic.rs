//! Read-only, local Clash Verge accounting. No proxy credentials, sockets or
//! remote requests. Only per-exit byte totals survive a process restart.
use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct View {
    pub online: bool,
    pub since: String,
    pub last: String,
    pub save_error: bool,
    pub rows: Vec<Row>,
    pub up: u64,
    pub down: u64,
}
pub struct Row {
    pub name: String,
    pub up: u64,
    pub down: u64,
}

static WORKER: Mutex<Option<(mpsc::Sender<()>, thread::JoinHandle<()>)>> = Mutex::new(None);
static DISPLAY: Mutex<Option<Display>> = Mutex::new(None);

pub fn start() {
    let Ok(mut worker) = WORKER.lock() else {
        return;
    };
    if worker.is_some() {
        return;
    }
    let (tx, rx) = mpsc::channel();
    if let Ok(handle) = thread::Builder::new()
        .name("traffic".into())
        .spawn(move || run(rx))
    {
        *worker = Some((tx, handle));
    }
}
pub fn stop() {
    if let Ok(mut w) = WORKER.lock() {
        if let Some((tx, thread)) = w.take() {
            let _ = tx.send(());
            let _ = thread.join();
        }
    }
}
pub fn view(period: usize) -> View {
    let dt = local_day().0;
    DISPLAY
        .lock()
        .ok()
        .and_then(|d| d.as_ref().map(|a| a.view(period, dt)))
        .unwrap_or_default()
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Date {
    year: u16,
    month: u16,
    weekday: u16,
    day: u16,
    hour: u16,
    min: u16,
    sec: u16,
    ms: u16,
}
#[repr(C)]
#[derive(Default)]
struct Overlapped {
    status: usize,
    high: usize,
    offset: [u32; 2],
    event: usize,
}

type Handle = *mut c_void;
#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(date: *mut Date);
    fn GetSystemTimePreciseAsFileTime(utc: *mut u64);
    fn SystemTimeToFileTime(date: *const Date, utc: *mut u64) -> i32;
    fn TzSpecificLocalTimeToSystemTime(
        zone: *const c_void,
        local: *const Date,
        utc: *mut Date,
    ) -> i32;
    fn ReadFile(h: Handle, dst: *mut u8, n: u32, read: *mut u32, op: *mut Overlapped) -> i32;
    fn WriteFile(h: Handle, src: *const u8, n: u32, written: *mut u32, op: *mut Overlapped) -> i32;
    fn GetOverlappedResultEx(
        h: Handle,
        op: *mut Overlapped,
        n: *mut u32,
        timeout: u32,
        alert: i32,
    ) -> i32;
    fn CancelIoEx(h: Handle, op: *mut Overlapped) -> i32;
    fn GetOverlappedResult(h: Handle, op: *mut Overlapped, n: *mut u32, wait: i32) -> i32;
}

fn now() -> u64 {
    let mut utc = 0;
    unsafe {
        GetSystemTimePreciseAsFileTime(&mut utc);
    }
    utc
}
fn file_time(d: &Date) -> Option<u64> {
    let mut utc = 0;
    (unsafe { SystemTimeToFileTime(d, &mut utc) } != 0).then_some(utc)
}
fn local_day() -> (u32, u64) {
    let mut d = Date::default();
    unsafe {
        GetLocalTime(&mut d);
    }
    let day = d.year as u32 * 10000 + d.month as u32 * 100 + d.day as u32;
    let midnight = Date {
        year: d.year,
        month: d.month,
        day: d.day,
        ..Date::default()
    };
    let mut utc = Date::default();
    let first =
        if unsafe { TzSpecificLocalTimeToSystemTime(std::ptr::null(), &midnight, &mut utc) } != 0 {
            file_time(&utc).unwrap_or(u64::MAX)
        } else {
            u64::MAX
        };
    (day, first)
}
// Go's RFC3339Nano timestamps can have variable fractional precision and
// an explicit offset. Compare on the same 100 ns clock as the local polls.
fn timestamp(s: &str) -> Option<u64> {
    if !s.is_ascii() || s.len() < 20 {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |p: &str| {
        if p.bytes().all(|v| v.is_ascii_digit()) {
            p.parse::<u16>().ok()
        } else {
            None
        }
    };
    let t = Date {
        year: num(&s[..4])?,
        month: num(&s[5..7])?,
        day: num(&s[8..10])?,
        hour: num(&s[11..13])?,
        min: num(&s[14..16])?,
        sec: num(&s[17..19])?,
        ..Date::default()
    };
    let mut end = 19;
    let mut f = 0;
    if b[end] == b'.' {
        end += 1;
        let mut place = 1_000_000;
        while end < b.len() && b[end].is_ascii_digit() {
            f += (b[end] - b'0') as u64 * place;
            place /= 10;
            end += 1;
        }
        if !(21..=29).contains(&end) {
            return None;
        }
    }
    let time = file_time(&t)?.checked_add(f)?;
    if &s[end..] == "Z" {
        return Some(time);
    }
    if b.len() != end + 6 || b[end + 3] != b':' {
        return None;
    }
    let (h, m) = (num(&s[end + 1..end + 3])?, num(&s[end + 4..])?);
    if h > 23 || m > 59 {
        return None;
    }
    let offset = (h as u64 * 60 + m as u64) * 600_000_000;
    match b[end] {
        b'+' => time.checked_sub(offset),
        b'-' => time.checked_add(offset),
        _ => None,
    }
}

// One overlapped operation at a time. The OS must finish using the stack
// OVERLAPPED and byte slice before either is dropped, including on timeout.
fn transfer(h: Handle, data: &mut [u8], sending: bool, deadline: Instant) -> Option<usize> {
    let mut op = Overlapped::default();
    let mut count = 0;
    let ms = deadline
        .checked_duration_since(Instant::now())?
        .as_millis()
        .max(1) as u32;
    unsafe {
        let ok = if sending {
            WriteFile(h, data.as_ptr(), data.len() as u32, &mut count, &mut op)
        } else {
            ReadFile(h, data.as_mut_ptr(), data.len() as u32, &mut count, &mut op)
        };
        if ok == 0 {
            match std::io::Error::last_os_error().raw_os_error() {
                Some(109) if !sending => return Some(0), // broken pipe, normal close
                Some(997) => (),                         // pending
                _ => return None,
            }
        }
        if GetOverlappedResultEx(h, &mut op, &mut count, ms, 0) == 0 {
            let error = std::io::Error::last_os_error().raw_os_error();
            CancelIoEx(h, &mut op);
            GetOverlappedResult(h, &mut op, &mut count, 1);
            return if !sending && error == Some(109) {
                Some(0)
            } else {
                None
            };
        }
    }
    Some(count as usize)
}
fn body(buf: &[u8]) -> Option<&str> {
    let pos = buf[..buf.len().min(16384)]
        .windows(4)
        .position(|s| s == b"\r\n\r\n")?;
    let mut headers = std::str::from_utf8(&buf[..pos]).ok()?.split("\r\n");
    let status = headers.next()?;
    if !(status.starts_with("HTTP/1.1 200 ") || status.starts_with("HTTP/1.0 200 ")) {
        return None;
    }
    let payload = &buf[pos + 4..];
    for line in headers {
        let (k, v) = line.split_once(':')?;
        if k.eq_ignore_ascii_case("transfer-encoding")
            || (k.eq_ignore_ascii_case("content-length")
                && v.trim().parse::<usize>().ok()? != payload.len())
        {
            return None;
        }
    }
    std::str::from_utf8(payload).ok()
}
fn query<T>(
    buf: &mut Vec<u8>,
    path: &str,
    decode: impl FnOnce(&str) -> Option<T>,
) -> Option<(T, usize)> {
    let mut used = 0;
    let result = (|| {
        let pipe = OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(0x10000)
            .custom_flags(0x40000000)
            .open(r"\\.\pipe\verge-mihomo")
            .ok()?;
        let mut request =
            format!("GET {path} HTTP/1.0\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .into_bytes();
        let h = pipe.as_raw_handle();
        let until = Instant::now() + Duration::from_millis(1500);
        if transfer(h, &mut request, true, until)? != request.len() {
            return None;
        }
        loop {
            if used == buf.len() {
                if used >= 16 * 1024 * 1024 {
                    return None;
                }
                buf.resize(used * 2, 0);
            }
            let n = transfer(h, &mut buf[used..], false, until)?;
            if n == 0 {
                break;
            }
            used += n;
        }
        Some((decode(body(&buf[..used])?)?, used))
    })();
    buf[..used].fill(0);
    result
}

// Streaming JSON cursor. All ordinary keys and metadata stay borrowed from
// the temporary pipe buffer. Skip unrelated values without allocating a DOM.
use std::borrow::Cow;
struct Json<'a>(&'a str);
impl<'a> Json<'a> {
    fn peek(&mut self) -> Option<u8> {
        self.0 = self.0.trim_start_matches([' ', '\n', '\r', '\t']);
        self.0.as_bytes().first().copied()
    }
    fn take(&mut self, c: u8) -> bool {
        if self.peek() != Some(c) {
            return false;
        }
        self.0 = &self.0[1..];
        true
    }
    fn read(&mut self, c: u8) -> Option<()> {
        self.take(c).then_some(())
    }
    fn literal(&mut self, token: &str) -> Option<()> {
        self.0 = self.0.strip_prefix(token)?;
        Some(())
    }
    fn finish(&mut self) -> Option<()> {
        self.peek().is_none().then_some(())
    }
    fn hex(&mut self) -> Option<u32> {
        let digits = self.0.get(..4)?;
        if !digits.bytes().all(|v| v.is_ascii_hexdigit()) {
            return None;
        }
        self.0 = &self.0[4..];
        u32::from_str_radix(digits, 16).ok()
    }
    fn text(&mut self) -> Option<Cow<'a, str>> {
        self.read(b'"')?;
        let mut tmp = None;
        loop {
            let n = self
                .0
                .bytes()
                .position(|b| b < 32 || b == b'"' || b == b'\\')?;
            let part = &self.0[..n];
            self.0 = &self.0[n..];
            if self.0.as_bytes()[0] < 32 {
                return None;
            }
            if self.take(b'"') {
                if let Some(mut owned) = tmp {
                    String::push_str(&mut owned, part);
                    return Some(Cow::Owned(owned));
                }
                return Some(Cow::Borrowed(part));
            }
            self.read(b'\\')?;
            let out = tmp.get_or_insert_with(String::new);
            out.push_str(part);
            let escape = *self.0.as_bytes().first()?;
            if !escape.is_ascii() {
                return None;
            }
            self.0 = &self.0[1..];
            out.push(match escape {
                b'"' | b'\\' | b'/' => escape as char,
                b'n' => '\n',
                b't' => '\t',
                b'r' => '\r',
                b'b' => '\x08',
                b'f' => '\x0c',
                b'u' => {
                    let mut code = self.hex()?;
                    if (0xd800..=0xdbff).contains(&code) {
                        self.literal("\\u")?;
                        let low = self.hex()?;
                        if !(0xdc00..=0xdfff).contains(&low) {
                            return None;
                        }
                        code = 0x10000 + ((code - 0xd800) << 10) + low - 0xdc00;
                    }
                    char::from_u32(code)?
                }
                _ => return None,
            });
        }
    }
    fn map(&mut self, mut field: impl FnMut(&str, &mut Self) -> Option<()>) -> Option<()> {
        self.read(b'{')?;
        if self.take(b'}') {
            return Some(());
        }
        loop {
            let key = self.text()?;
            self.read(b':')?;
            field(&key, self)?;
            if self.take(b'}') {
                return Some(());
            }
            self.read(b',')?;
        }
    }
    fn list(&mut self, mut item: impl FnMut(&mut Self) -> Option<()>) -> Option<()> {
        self.read(b'[')?;
        if self.take(b']') {
            return Some(());
        }
        loop {
            item(self)?;
            if self.take(b']') {
                return Some(());
            }
            self.read(b',')?;
        }
    }
    fn number(&mut self) -> Option<&'a str> {
        self.peek()?;
        let n = self
            .0
            .bytes()
            .take_while(|v| matches!(*v, b'0'..=b'9' | b'-' | b'+' | b'e' | b'E' | b'.'))
            .count();
        if n == 0 || n > 128 {
            return None;
        }
        let raw = &self.0[..n];
        self.0 = &self.0[n..];
        Some(raw)
    }
    fn skip(&mut self, depth: u8) -> Option<()> {
        if depth >= 64 {
            return None;
        }
        match self.peek()? {
            b'{' => self.map(|_, v| v.skip(depth + 1)),
            b'[' => self.list(|v| v.skip(depth + 1)),
            b'"' => self.text().map(drop),
            b'n' => self.literal("null"),
            b'f' => self.literal("false"),
            b't' => self.literal("true"),
            _ => self.number()?.parse::<f64>().ok().map(drop),
        }
    }
}

type Catalog = HashMap<String, bool>;
fn proxy(j: &mut Json, nodes: &mut Catalog) -> Option<()> {
    let (mut name, mut real, mut group) = (None, false, false);
    j.map(|key, v| {
        match key {
            "name" => name = Some(v.text()?),
            "type" => {
                real = matches!(
                    v.text()?.to_ascii_lowercase().as_str(),
                    "shadowsocks"
                        | "shadowsocksr"
                        | "snell"
                        | "socks5"
                        | "http"
                        | "vmess"
                        | "vless"
                        | "trojan"
                        | "hysteria"
                        | "hysteria2"
                        | "wireguard"
                        | "tuic"
                        | "ssh"
                        | "mieru"
                        | "anytls"
                        | "sudoku"
                        | "masque"
                        | "trusttunnel"
                )
            }
            "all" => {
                group = v.peek()? != b'n';
                v.skip(0)?;
            }
            _ => v.skip(0)?,
        }
        Some(())
    })?;
    if let Some(n) = name {
        if !n.trim().is_empty() && n.len() <= 4096 {
            *nodes.entry(n.into_owned()).or_insert(true) &= real && !group;
        }
    }
    Some(())
}
fn catalog(text: &str, providers: bool) -> Option<Catalog> {
    let mut nodes = Catalog::new();
    let mut seen = false;
    let mut j = Json(text);
    let key = if providers { "providers" } else { "proxies" };
    j.map(|k, v| {
        if k != key {
            return v.skip(0);
        }
        if seen {
            return None;
        }
        seen = true;
        v.map(|_, p| {
            if !providers {
                return proxy(p, &mut nodes);
            }
            p.map(|sub, list| {
                if sub == "proxies" && list.peek() == Some(b'[') {
                    list.list(|entry| proxy(entry, &mut nodes))
                } else {
                    list.skip(0)
                }
            })
        })
    })?;
    j.finish()?;
    seen.then_some(nodes)
}

#[derive(Clone, Debug)]
struct Flow {
    start: u64,
    node: String,
    up: u64,
    down: u64,
}
type Flows = HashMap<String, Flow>;
fn flow<'a>(j: &mut Json<'a>, nodes: &Catalog, rows: &mut Flows) -> Option<()> {
    let (mut id, mut start, mut node, mut up, mut down) = (None, None, None, None, None);
    let mut user = false;
    let mut fields = 0u8;
    j.map(|key, v| {
        let bit = match key {
            "metadata" => 1,
            "chains" => 2,
            "id" => 4,
            "start" => 8,
            "upload" => 16,
            "download" => 32,
            _ => 0,
        };
        if (fields & bit) != 0 {
            return None;
        }
        fields |= bit;
        if v.peek()? == b'n' {
            return v.literal("null");
        }
        match key {
            "metadata" => v.map(|name, m| {
                if name != "type" {
                    return m.skip(0);
                }
                let t = m.text()?;
                user = !t.trim().is_empty() && !t.eq_ignore_ascii_case("inner");
                Some(())
            })?,
            "chains" => v.list(|e| {
                if node.is_some() {
                    return e.skip(0);
                }
                node = Some(e.text()?);
                Some(())
            })?,
            "id" => id = Some(v.text()?),
            "start" => start = Some(v.text()?),
            "upload" => up = Some(v.number()?.parse::<u64>().ok()?),
            "download" => down = Some(v.number()?.parse::<u64>().ok()?),
            _ => v.skip(0)?,
        }
        Some(())
    })?;
    if let (true, Some(id), Some(start), Some(n), Some(up), Some(down)) =
        (user, id, start, node, up, down)
    {
        if !id.is_empty()
            && id.len() <= 512
            && nodes.get(n.as_ref()) == Some(&true)
            && !matches!(
                n.as_ref(),
                "DIRECT" | "REJECT" | "REJECT-DROP" | "PASS" | "COMPATIBLE"
            )
        {
            if let Some(start) = timestamp(&start) {
                rows.entry(id.into_owned()).or_insert_with(|| Flow {
                    start,
                    node: n.into_owned(),
                    up,
                    down,
                });
            }
        }
    }
    Some(())
}
fn connections(text: &str, nodes: &Catalog) -> Option<Flows> {
    let mut rows = Flows::new();
    let mut seen = false;
    let mut j = Json(text);
    j.map(|key, v| {
        if key != "connections" {
            return v.skip(0);
        }
        if seen {
            return None;
        }
        seen = true;
        if v.peek()? == b'n' {
            return v.literal("null");
        }
        v.list(|c| flow(c, nodes, &mut rows))
    })?;
    j.finish()?;
    seen.then_some(rows)
}

#[derive(Default, Clone, Copy)]
struct Pair {
    up: u64,
    down: u64,
}
impl Pair {
    fn add(&mut self, up: u64, down: u64) {
        self.up = self.up.saturating_add(up);
        self.down = self.down.saturating_add(down);
    }
}
#[derive(Default)]
struct Display {
    since: String,
    last: String,
    save_error: bool,
    online: bool,
    day: u32,
    nodes: Catalog,
    totals: HashMap<String, [Pair; 3]>,
    dirty: bool,
}
impl Display {
    fn view(&self, period: usize, day: u32) -> View {
        let mut result = View {
            online: self.online,
            since: self.since.clone(),
            last: self.last.clone(),
            save_error: self.save_error,
            ..View::default()
        };
        let same = match period {
            0 => day == self.day,
            1 => day / 100 == self.day / 100,
            2 => true,
            _ => false,
        };
        for (name, counts) in &self.totals {
            let Pair { up, down } = if same {
                counts[period]
            } else {
                Pair::default()
            };
            if up != 0 || down != 0 || self.nodes.get(name) == Some(&true) {
                result.rows.push(Row {
                    name: name.clone(),
                    up,
                    down,
                });
                result.up = result.up.saturating_add(up);
                result.down = result.down.saturating_add(down);
            }
        }
        for (name, real) in &self.nodes {
            if *real && !self.totals.contains_key(name) {
                result.rows.push(Row {
                    name: name.clone(),
                    up: 0,
                    down: 0,
                });
            }
        }
        result.rows.sort_unstable_by(|a, b| {
            b.up.saturating_add(b.down)
                .cmp(&a.up.saturating_add(a.down))
                .then_with(|| a.name.cmp(&b.name))
        });
        result
    }
    // The 3.3 ledger is also the rollback format. Reject unknown/incomplete
    // records without overwriting a file from a newer version.
    fn encode(&self) -> Vec<u8> {
        use std::fmt::Write;
        let mut s = format!(
            r#"{{"Version":1,"Since":"{}","Last":"{}","Day":{},"Nodes":["#,
            self.since, self.last, self.day
        );
        let mut names: Vec<_> = self.totals.keys().collect();
        names.sort_unstable();
        for (i, name) in names.into_iter().enumerate() {
            if i != 0 {
                s.push(',');
            }
            s.push_str("{\"Name\":\"");
            for ch in name.chars() {
                match ch {
                    '"' => s.push_str("\\\""),
                    '\\' => s.push_str("\\\\"),
                    c if c < ' ' => {
                        let _ = write!(&mut s, "\\u{:04x}", c as u32);
                    }
                    c => s.push(c),
                }
            }
            s.push('"');
            for (tag, p) in ["Today", "Month", ""].iter().zip(&self.totals[name]) {
                let _ = write!(&mut s, r#","{tag}Up":{},"{tag}Down":{}"#, p.up, p.down);
            }
            s.push('}');
        }
        s.push_str("]}");
        s.into_bytes()
    }
    fn decode(bytes: &[u8]) -> Option<Self> {
        let raw = std::str::from_utf8(bytes)
            .ok()?
            .trim_start_matches('\u{feff}');
        let mut j = Json(raw);
        let mut d = Self::default();
        let mut fields = std::collections::HashSet::new();
        j.map(|k, v| {
            if !fields.insert(k.to_owned()) {
                return None;
            }
            match k {
                "Version" if v.number()? == "1" => {}
                "Since" => d.since = v.text()?.into_owned(),
                "Last" => d.last = v.text()?.into_owned(),
                "Day" => d.day = v.number()?.parse().ok()?,
                "Nodes" => v.list(|row| {
                    let mut name = String::new();
                    let mut n = [0u64; 6];
                    let mut seen = 0u8;
                    row.map(|k, z| {
                        let i = [
                            "TodayUp",
                            "TodayDown",
                            "MonthUp",
                            "MonthDown",
                            "Up",
                            "Down",
                            "Name",
                        ]
                        .iter()
                        .position(|f| *f == k)?;
                        if seen & (1 << i) != 0 {
                            return None;
                        }
                        seen |= 1 << i;
                        if i == 6 {
                            name = z.text()?.into_owned()
                        } else {
                            n[i] = z.number()?.parse::<i64>().ok()?.try_into().ok()?
                        }
                        Some(())
                    })?;
                    if seen != 127
                        || name.trim().is_empty()
                        || n[0] > n[2]
                        || n[1] > n[3]
                        || n[2] > n[4]
                        || n[3] > n[5]
                    {
                        return None;
                    }
                    if d.totals
                        .insert(
                            name,
                            std::array::from_fn(|i| Pair {
                                up: n[2 * i],
                                down: n[2 * i + 1],
                            }),
                        )
                        .is_some()
                    {
                        return None;
                    }
                    Some(())
                })?,
                _ => return None,
            }
            Some(())
        })?;
        j.finish()?;
        fn check(s: &str) -> Option<u32> {
            if s.len() != 19 || !s.is_ascii() || s.as_bytes()[10] != b' ' {
                return None;
            }
            timestamp(&(s.replace(' ', "T") + "Z"))?;
            s[..10].replace('-', "").parse().ok()
        }
        check(&d.since)?;
        if fields.len() != 5 || check(&d.last)? != d.day {
            return None;
        }
        Some(d)
    }
}
pub fn stamp() -> String {
    let mut t = Date::default();
    unsafe {
        GetLocalTime(&mut t);
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.year, t.month, t.day, t.hour, t.min, t.sec
    )
}
fn dated(day: u32) -> String {
    let now = stamp();
    format!(
        "{:04}-{:02}-{:02} {}",
        day / 10000,
        day / 100 % 100,
        day % 100,
        &now[11..]
    )
}
pub fn ledger_check() -> bool {
    let (p, d) = load();
    p.is_some()
        && (d.day == 0 || Display::decode(&d.encode()).is_some_and(|v| v.encode() == d.encode()))
}

#[derive(Default)]
struct Observer {
    start: u64,
    last: u64,
    previous: Flows,
}
impl Observer {
    fn observe(
        &mut self,
        d: &mut Display,
        mut rows: Flows,
        requested: u64,
        at: u64,
        (day, midnight): (u32, u64),
    ) {
        d.online = true;
        d.last = dated(day);
        if d.since.is_empty() {
            d.since = d.last.clone();
            d.dirty = true;
        }
        let new_month = day / 100 != d.day / 100;
        let new_day = day != d.day;
        if new_day {
            for v in d.totals.values_mut() {
                v[0] = Pair::default();
                if new_month {
                    v[1] = Pair::default();
                }
            }
            d.day = day;
            if !d.totals.is_empty() {
                d.dirty = true;
            }
        }
        // Any gap, sleep or discontinuous wall clock establishes a new
        // baseline. Never charge pre-existing traffic on startup/reconnect.
        if self.last != 0
            && self.last <= requested
            && requested <= at
            && at - self.last <= 50_000_000
        {
            for (id, f) in &mut rows {
                let (up, down) = match self.previous.get(id) {
                    Some(p) if p.start == f.start => {
                        if p.node != f.node {
                            continue;
                        }
                        f.up = f.up.max(p.up);
                        f.down = f.down.max(p.down);
                        (f.up - p.up, f.down - p.down)
                    }
                    _ if self.start < f.start && f.start <= at => (f.up, f.down),
                    _ => continue,
                };
                if up == 0 && down == 0 {
                    continue;
                }
                let stats = d.totals.entry(f.node.clone()).or_default();
                if !new_day || f.start >= midnight {
                    stats[0].add(up, down);
                }
                if !new_month || f.start >= midnight {
                    stats[1].add(up, down);
                }
                stats[2].add(up, down);
                d.dirty = true;
            }
        }
        self.start = requested.min(at);
        self.last = at;
        self.previous = rows;
    }
}

fn load() -> (Option<PathBuf>, Display) {
    let Some(home) = std::env::var_os("LOCALAPPDATA") else {
        return (None, Display::default());
    };
    let file = PathBuf::from(home)
        .join("Qingzhou")
        .join("node-traffic.json");
    match fs::metadata(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return (Some(file), Display::default())
        }
        Ok(meta) if meta.len() <= 8 * 1024 * 1024 => {
            if let Some(d) = fs::read(&file).ok().and_then(|b| Display::decode(&b)) {
                return (Some(file), d);
            }
        }
        _ => (),
    }
    // Leave an unreadable ledger alone.
    (None, Display::default())
}
fn save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let tmp = path.with_extension("json.rust-new");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, path)
}
fn flush(path: Option<&Path>) {
    let Some(path) = path else { return };
    let data = {
        let Ok(mut guard) = DISPLAY.lock() else {
            return;
        };
        let Some(d) = guard.as_mut() else { return };
        if !d.dirty {
            return;
        }
        d.encode()
    };
    let ok = save(path, &data).is_ok();
    if let Ok(mut guard) = DISPLAY.lock() {
        if let Some(d) = guard.as_mut() {
            d.save_error = !ok;
            d.dirty = !ok
        }
    }
}
fn run(rx: mpsc::Receiver<()>) {
    let (path, mut initial) = load();
    initial.save_error = path.is_none();
    if let Ok(mut d) = DISPLAY.lock() {
        *d = Some(initial);
    } else {
        return;
    }
    let mut observer = Observer::default();
    let mut buffer = vec![0; 128 * 1024];
    let mut refresh = Instant::now();
    let mut write = Instant::now() + Duration::from_secs(12);
    let mut nodes = Catalog::new();
    let mut failures = 0;
    loop {
        let result = (|| {
            if Instant::now() >= refresh {
                nodes = query(&mut buffer, "/proxies", |text| catalog(text, false))?.0;
                if let Some((more, _)) = query(&mut buffer, "/providers/proxies", |text| {
                    catalog(text, true)
                }) {
                    for (name, real) in more {
                        *nodes.entry(name).or_insert(true) &= real;
                    }
                }
                DISPLAY.lock().ok()?.as_mut()?.nodes = nodes.clone();
                refresh = Instant::now() + Duration::from_secs(60);
            }
            let requested = now();
            let (rows, n) = query(&mut buffer, "/connections", |text| {
                connections(text, &nodes)
            })?;
            let at = now();
            observer.observe(
                DISPLAY.lock().ok()?.as_mut()?,
                rows,
                requested,
                at,
                local_day(),
            );
            Some(n)
        })();
        let delay = if let Some(size) = result {
            failures = 0;
            if size > 2_000_000 {
                740
            } else if size > 650_000 {
                420
            } else {
                260
            }
        } else {
            if let Ok(mut d) = DISPLAY.lock() {
                if let Some(d) = d.as_mut() {
                    d.online = false;
                }
            }
            if failures == 0 {
                flush(path.as_deref());
            }
            observer = Observer::default();
            refresh = Instant::now();
            failures += 1;
            if failures < 3 {
                1400
            } else {
                5000
            }
        };
        if Instant::now() >= write {
            flush(path.as_deref());
            write = Instant::now() + Duration::from_secs(12);
            if buffer.len() > 1024 * 1024 && result.unwrap_or(0) < 256 * 1024 {
                buffer = vec![0; 256 * 1024];
            }
        }
        if !matches!(
            rx.recv_timeout(Duration::from_millis(delay)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
    flush(path.as_deref());
    if let Ok(mut d) = DISPLAY.lock() {
        if let Some(d) = d.as_mut() {
            d.online = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = r#"{"metadata":{"network":"tcp","type":"Tun","host":"test.invalid","extra":{"a":2.7e3}},
        "id":"private-test-connection","start":"2026-11-30T23:59:59.761345284+08:00",
        "chains":["模拟A","自动"],"upload":7,"download":4400000000}"#;
    fn flow_set(up: u64, down: u64, start: u64) -> Flows {
        HashMap::from([(
            "private-test-connection".to_owned(),
            Flow {
                node: "模拟A".to_owned(),
                up,
                down,
                start,
            },
        )])
    }
    #[test]
    fn strict_http() {
        assert!(body(b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\n{}").is_some());
        assert!(body(b"HTTP/1.0 401 Nope\r\n\r\n{}").is_none());
        assert!(body(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{}").is_none());
        assert!(body(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n{}").is_none());
    }
    #[test]
    fn dates_and_offsets() {
        assert_eq!(
            timestamp("2026-11-30T23:59:59.761345284+08:00").unwrap(),
            timestamp("2026-11-30T15:59:59.7613452Z").unwrap()
        );
        assert_eq!(
            timestamp("2026-11-30T10:59:59-05:00").unwrap(),
            timestamp("2026-11-30T15:59:59.0Z").unwrap()
        );
        assert!(timestamp("2026-02-30T00:00:00Z").is_none());
        assert!(timestamp("2026-03-01T00:00:00+10").is_none());
    }
    #[test]
    fn catalog_and_flow_filter() {
        let c=catalog(r#"{"proxies":{"a":{"name":"模拟A","type":"Hysteria2"},"b":{"name":"自动","all":["模拟A"],"type":"Selector"},"c":{"name":"放行","type":"Direct"}}}"#,false).unwrap();
        let more = catalog(
            r#"{"providers":{"test":{"proxies":[{"name":"\ud83d\udc09","type":"Vless"}]}}}"#,
            true,
        )
        .unwrap();
        assert_eq!(more["🐉"], true);
        assert!(c["模拟A"] && !c["自动"] && !c["放行"]);
        for bad in [
            SAMPLE.replace("Tun", "Inner"),
            SAMPLE.replace("模拟A", "放行"),
            SAMPLE.replace("模拟A", "DIRECT"),
            SAMPLE.replace("模拟A", "自动"),
            SAMPLE.replace("模拟A", "未知"),
        ] {
            let text = format!("{{\"connections\":[{bad}]}}");
            assert!(connections(&text, &c).unwrap().is_empty());
        }
        let text = format!("{{\"connections\":[{SAMPLE},{SAMPLE}],\"downloadTotal\":80000000000}}");
        let flows = connections(&text, &c).unwrap();
        assert_eq!(flows.len(), 1);
        let f = flows.values().next().unwrap();
        assert_eq!((&*f.node, f.up, f.down), ("模拟A", 7, 4400000000));
        assert!(connections(&text[..text.len() - 1], &c).is_none());
        assert!(connections(r#"{"connections":null}"#, &c)
            .unwrap()
            .is_empty());
    }
    #[test]
    fn high_water_and_reconnect() {
        let mut obs = Observer::default();
        let mut d = Display::default();
        let date = (20261130, 0);
        obs.observe(&mut d, flow_set(10, 100, 1), 8, 10, date);
        assert_eq!(d.view(2, date.0).down, 0);
        obs.observe(&mut d, flow_set(12, 140, 1), 18, 20, date);
        obs.observe(&mut d, flow_set(12, 140, 1), 28, 30, date);
        obs.observe(&mut d, flow_set(11, 90, 1), 38, 40, date);
        obs.observe(&mut d, flow_set(12, 143, 1), 48, 50, date);
        assert_eq!(d.view(2, date.0).down, 43);
        obs.observe(&mut d, flow_set(4, 300, 51), 58, 60, date);
        assert_eq!(d.view(0, date.0).up, 6);
        assert_eq!(d.view(1, date.0).down, 343);
        obs.observe(&mut d, flow_set(4, 800, 51), 60_000_000, 60_000_001, date);
        let mut fresh = Observer::default();
        fresh.observe(&mut d, flow_set(4, 1200, 51), 60_000_002, 60_000_003, date);
        assert_eq!(d.view(2, date.0).down, 343);
    }
    #[test]
    fn midnight_and_persistence() {
        let mut obs = Observer::default();
        let mut d = Display::default();
        obs.observe(&mut d, flow_set(0, 40, 1), 8, 10, (20261130, 0));
        obs.observe(&mut d, flow_set(1, 65, 1), 15, 20, (20261130, 0));
        obs.observe(&mut d, flow_set(2, 69, 1), 25, 30, (20261201, 24));
        obs.observe(&mut d, flow_set(3, 16, 31), 38, 40, (20261201, 24));
        let bytes = d.encode();
        let tag = b"private-test-connection";
        assert!(!bytes.windows(tag.len()).any(|v| v == tag));
        assert!(Display::decode(&bytes[..bytes.len() - 2]).is_none());
        let loaded = Display::decode(&bytes).unwrap();
        assert_eq!(loaded.view(2, 20261201).down, 45);
        assert_eq!(loaded.view(1, 20261201).down, 16);
        assert_eq!(loaded.view(0, 20261201).down, 16);
        assert_eq!(loaded.view(0, 20261202).down, 0);
    }
    #[test]
    fn ledger_33_compatibility() {
        let json = r#"{"Version":1,"Since":"2026-11-02 00:11:15","Last":"2026-12-13 22:55:12","Day":20261213,"Nodes":[{"Name":"测\"试\ud83d\udc09","TodayUp":123,"TodayDown":456,"MonthUp":234,"MonthDown":567,"Up":600,"Down":777}]}"#;
        let a = Display::decode(json.as_bytes()).unwrap();
        let b = Display::decode(&a.encode()).unwrap();
        assert_eq!(b.totals["测\"试🐉"][0].up, 123);
        assert_eq!(b.view(2, 20261213).down, 777);
        assert!(Display::decode(json.replace("\"Up\":600", "\"Up\":12").as_bytes()).is_none());
        assert!(Display::decode(json.replace("Version\":1", "Version\":2").as_bytes()).is_none());
    }
    // Explicit only. Reads public counters on the local pipe; never prints
    // names or connection metadata, and never opens the on-disk ledger.
    #[test]
    #[ignore]
    fn local_pipe_read_only() {
        let mut buf = vec![0; 128 * 1024];
        let nodes = query(&mut buf, "/proxies", |s| catalog(s, false)).map(|v| v.0);
        assert!(nodes.is_some(), "catalog unavailable");
        let nodes = nodes.unwrap();
        assert!(
            query(&mut buf, "/connections", |s| connections(s, &nodes)).is_some(),
            "snapshot unavailable"
        );
        assert!(buf.iter().all(|byte| *byte == 0));
    }
}
