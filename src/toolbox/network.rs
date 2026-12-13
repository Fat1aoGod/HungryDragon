//! Runs only on explicit request. No saved diagnostics, PAC execution or proxy credentials.
use super::{wide, H};
use std::{
    net::{Ipv4Addr, TcpStream, ToSocketAddrs},
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
    time::Duration,
};

const HOST: &str = "www.microsoft.com";
#[derive(Clone)]
pub(super) struct Check {
    pub state: u8,
    pub text: String,
    pub note: &'static str,
}
impl Check {
    fn new(state: u8, text: impl Into<String>, note: &'static str) -> Self {
        Self {
            state,
            text: text.into(),
            note,
        }
    }
}
#[repr(C)]
struct Address {
    flags: u64,
    next: *const Address,
    sock: *const u8,
    len: i32,
}
#[repr(C)]
struct Adapter {
    len: u32,
    index: u32,
    next: *const Adapter,
    id: usize,
    unicast: *const Address,
    extra: [usize; 4],
    desc: *const u16,
    name: *const u16,
    mac: [u8; 8],
    maclen: u32,
    flags: u32,
    mtu: u32,
    kind: u32,
    status: u32,
    ipv6: u32,
    zones: [u32; 16],
    prefix: usize,
    tx: u64,
    rx: u64,
    wins: usize,
    gateway: *const Address,
}
#[link(name = "iphlpapi")]
extern "system" {
    fn GetAdaptersAddresses(
        family: u32,
        flags: u32,
        r: usize,
        buf: *mut Adapter,
        len: *mut u32,
    ) -> u32;
    fn IcmpCreateFile() -> H;
    fn IcmpSendEcho(
        h: H,
        dest: u32,
        req: *const u8,
        n: u16,
        opt: usize,
        out: *mut u8,
        len: u32,
        timeout: u32,
    ) -> u32;
    fn IcmpCloseHandle(h: H) -> i32;
}
#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(
        name: *const u16,
        access: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> H;
    fn WinHttpSetTimeouts(h: H, r: i32, c: i32, s: i32, recv: i32) -> i32;
    fn WinHttpConnect(h: H, host: *const u16, port: u16, r: u32) -> H;
    fn WinHttpOpenRequest(
        h: H,
        verb: *const u16,
        path: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> H;
    fn WinHttpSetOption(h: H, opt: u32, value: *const u32, len: u32) -> i32;
    fn WinHttpSendRequest(
        h: H,
        headers: *const u16,
        n: u32,
        body: usize,
        size: u32,
        total: u32,
        context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(h: H, r: usize) -> i32;
    fn WinHttpCloseHandle(h: H) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(
        root: H,
        key: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        out: *mut u8,
        size: *mut u32,
    ) -> i32;
}
#[link(name = "dnsapi")]
extern "system" {
    fn DnsFlushResolverCache() -> i32;
}
pub(super) fn flush() -> bool {
    unsafe { DnsFlushResolverCache() != 0 }
}
unsafe fn text(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while n < 512 && *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n)).to_ascii_lowercase()
}
unsafe fn addresses(mut p: *const Address) -> Vec<Ipv4Addr> {
    let mut out = vec![];
    while !p.is_null() {
        let a = &*p;
        p = a.next;
        if !a.sock.is_null() && a.len >= 8 && a.sock.cast::<u16>().read_unaligned() == 2 {
            let ip = Ipv4Addr::from(a.sock.add(4).cast::<[u8; 4]>().read_unaligned());
            if !ip.is_unspecified() && !ip.is_loopback() {
                out.push(ip);
            }
        }
    }
    out
}
fn game_lan(n: &str) -> bool {
    n.contains("radmin") || n.contains("famatech")
}
fn link() -> Option<(Ipv4Addr, Option<Ipv4Addr>)> {
    let mut size = 16 * 1024u32;
    let mut best = None;
    let mut score = -1;
    for _ in 0..3 {
        if size > 4 * 1024 * 1024 {
            return None;
        }
        let mut mem = vec![0u64; size.div_ceil(8) as usize];
        let mut p = mem.as_mut_ptr() as *mut Adapter;
        unsafe {
            match GetAdaptersAddresses(2, 0x80 | 2 | 4 | 8, 0, p, &mut size) {
                0 => (),
                111 => continue,
                _ => return None,
            }
            while !p.is_null() {
                if (*p).len < (std::mem::size_of::<Adapter>() as u32) {
                    break;
                }
                let a = &*p;
                p = a.next.cast_mut();
                if a.status != 1 || a.kind == 24 {
                    continue;
                }
                let desc = format!("{} {}", text(a.desc), text(a.name));
                if game_lan(&desc) {
                    continue;
                }
                let physical = matches!(a.kind, 6 | 62 | 69 | 71 | 117)
                    && ![
                        "virtual",
                        "vmware",
                        "hyper-v",
                        "vpn",
                        "wintun",
                        "tap-windows",
                        "loopback",
                        "clash",
                    ]
                    .iter()
                    .any(|s| desc.contains(s));
                let gw = addresses(a.gateway).first().copied();
                for ip in addresses(a.unicast) {
                    let s = i32::from(!ip.is_link_local()) * 8
                        + i32::from(gw.is_some()) * 4
                        + i32::from(physical) * 2;
                    if s > score {
                        best = Some((ip, gw));
                        score = s
                    }
                }
            }
        }
        break;
    }
    best
}
fn ping(ip: Ipv4Addr) -> bool {
    unsafe {
        let h = IcmpCreateFile();
        if h == 0 || h == -1 {
            return false;
        }
        let mut reply = [0u64; 64];
        let n = IcmpSendEcho(
            h,
            u32::from_ne_bytes(ip.octets()),
            b"QZ".as_ptr(),
            2,
            0,
            reply.as_mut_ptr().cast(),
            512,
            1000,
        );
        IcmpCloseHandle(h);
        n > 0 && (reply[0] >> 32) == 0
    }
}
struct Http(H);
impl Drop for Http {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn web() -> bool {
    unsafe {
        let session = Http(WinHttpOpen(wide("Qingzhou").as_ptr(), 1, null(), null(), 0));
        if session.0 == 0 || WinHttpSetTimeouts(session.0, 2000, 2500, 3000, 3500) == 0 {
            return false;
        }
        let connection = Http(WinHttpConnect(session.0, wide(HOST).as_ptr(), 443, 0));
        if connection.0 == 0 {
            return false;
        }
        let req = Http(WinHttpOpenRequest(
            connection.0,
            wide("HEAD").as_ptr(),
            wide("/").as_ptr(),
            null(),
            null(),
            null(),
            0x800000,
        ));
        // Disable cookies, automatic redirects and automatic authentication.
        req.0 != 0
            && WinHttpSetOption(req.0, 63, &7, 4) != 0
            && WinHttpSendRequest(req.0, null(), 0, 0, 0, 0, 0) != 0
            && WinHttpReceiveResponse(req.0, 0) != 0
    }
}
fn timed(ms: u64, f: impl FnOnce() -> bool + Send + 'static) -> bool {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_millis(ms)).unwrap_or(false)
}
fn ports(config: &str) -> Vec<u16> {
    let mut values = Vec::new();
    for v in config.to_ascii_lowercase().split(';') {
        let mut token = v.trim();
        if let Some((key, t)) = token.split_once('=') {
            if !matches!(key.trim(), "http" | "https" | "socks" | "socks5") {
                continue;
            }
            token = t.trim()
        }
        if let Some((scheme, t)) = token.split_once("://") {
            if !matches!(scheme, "http" | "https" | "socks" | "socks5") {
                continue;
            }
            token = t
        }
        let Some((host, port)) = token.strip_suffix('/').unwrap_or(token).split_once(':') else {
            continue;
        };
        if !matches!(host, "localhost" | "127.0.0.1")
            || port.len() > 5
            || !port.bytes().all(|b| b.is_ascii_digit())
        {
            continue;
        }
        if let Ok(n) = port.parse::<u16>() {
            if n > 0 && !values.contains(&n) {
                values.push(n)
            }
        }
        if values.len() >= 2 {
            break;
        }
    }
    values
}
fn proxy() -> Check {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
    let read = |name: &str, flags: u32| -> Option<Vec<u16>> {
        let mut v = vec![0u16; 4096];
        let mut n = 8192;
        let err = unsafe {
            RegGetValueW(
                -2147483647,
                key.as_ptr(),
                wide(name).as_ptr(),
                flags,
                null_mut(),
                v.as_mut_ptr().cast(),
                &mut n,
            )
        };
        if err == 2 {
            return Some(vec![]);
        }
        if err != 0 {
            return None;
        }
        v.truncate(n as usize / 2);
        Some(v)
    };
    let Some(enabled) = read("ProxyEnable", 16) else {
        return Check::new(0, "无法读取代理设置", "可在 Windows 网络设置中查看。");
    };
    if !enabled.iter().any(|&n| n > 0) {
        if read("AutoConfigURL", 2).is_some_and(|v| v.iter().any(|&n| n != 0)) {
            return Check::new(
                0,
                "使用自动配置脚本",
                "没有运行代理脚本，请在代理设置中核对。",
            );
        }
        return Check::new(1, "未启用手动代理", "Clash 的 TUN 模式可以独立工作。");
    }
    let list = ports(
        String::from_utf16_lossy(&read("ProxyServer", 2).unwrap_or_default())
            .trim_end_matches('\0'),
    );
    if list.is_empty() {
        return Check::new(
            0,
            "没有识别出本地端口",
            "只测试本机回环地址，不连接其他代理服务器。",
        );
    }
    for p in list {
        if TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, p).into(), Duration::from_millis(650))
            .is_err()
        {
            return Check::new(
                2,
                format!("端口 {} 未连通", p),
                "请确认 Clash 正在运行，并核对系统代理端口。",
            );
        }
    }
    Check::new(
        1,
        "本地端口有响应",
        "代理程序在监听，节点是否可用还需另外测试。",
    )
}
pub(super) fn run(mut report: impl FnMut(usize, Check)) -> String {
    let link = link();
    report(
        0,
        match link {
            Some((ip, _)) if ip.is_link_local() => Check::new(
                2,
                ip.to_string(),
                "只获取到临时地址，请检查路由器是否正常分配地址。",
            ),
            Some((ip, _)) => Check::new(1, ip.to_string(), "网卡已获得 IPv4 地址。"),
            None => Check::new(
                2,
                "没有可用的 IPv4 地址",
                "检查网线或 Wi-Fi。纯 IPv6 网络也可能正常。",
            ),
        },
    );
    report(
        1,
        match link.and_then(|v| v.1) {
            Some(ip) if ping(ip) => Check::new(1, ip.to_string(), "网关有回应，本机可以与它通信。"),
            Some(_) => Check::new(
                2,
                "网关未回应",
                "部分路由器会忽略 Ping，请结合外网结果判断。",
            ),
            None => Check::new(0, "没有 IPv4 网关", "部分隧道和 IPv6 网络没有 IPv4 网关。"),
        },
    );
    let dns = timed(2500, || {
        (HOST, 443)
            .to_socket_addrs()
            .is_ok_and(|mut v| v.next().is_some())
    });
    report(
        2,
        if dns {
            Check::new(1, "解析成功", "系统能解析 www.microsoft.com。")
        } else {
            Check::new(
                2,
                "解析失败或超时",
                "单个域名失败不等于断网，可清理 DNS 缓存后复测。",
            )
        },
    );
    let web = timed(4000, web);
    report(
        3,
        if web {
            Check::new(
                1,
                "微软网站有回应",
                "通过 HTTPS 直连，未使用浏览器的系统代理。",
            )
        } else {
            Check::new(2, "直连没有通过", "网站暂不可达，或网络要求使用代理。")
        },
    );
    let p = proxy();
    let bad = p.state == 2;
    report(4, p);
    if bad && web {
        "外网直连正常。请先核对本机代理端口。"
    } else if dns && web {
        "域名解析和外网直连正常。单个应用异常时请检查它的代理设置。"
    } else if web {
        "外网有回应，但域名解析测试超时。"
    } else if link.is_none_or(|v| v.0.is_link_local()) {
        "请先检查网络连接和路由器地址分配。"
    } else if !dns {
        "请先检查本地网络，再尝试清理 DNS 缓存。"
    } else if bad {
        "请核对本机代理，再用浏览器测试其他网站。"
    } else {
        "能解析域名，直连测试没有回应。请尝试访问其他网站。"
    }
    .to_owned()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_loopback() {
        assert_eq!(ports("http=127.0.0.1:443;https=localhost:443;socks5=socks://127.0.0.1:2387/;localhost:123"), vec![443,2387]);
        assert!(ports(
            "localhost:65536;127.0.0.1:0;localhost.bad:88;8.8.8.8:80;https://127.0.0.1:90/a"
        )
        .is_empty());
        assert!(game_lan("radmin vpn") && game_lan("famatech") && !game_lan("ethernet"));
        assert_eq!(std::mem::offset_of!(Adapter, gateway), 208);
    }
}
