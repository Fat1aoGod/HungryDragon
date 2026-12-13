//! 3.3 process groups, aliases and stable per-executable preference keys.
use super::*;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_keys_match_original_sha256_prefix() {
        for (name, hash) in [
            (
                r"C:\Program Files\测试\Tool.exe",
                "35b135cd5972435bebf21760",
            ),
            ("runtime|node.exe|Codex", "c972b1b4eadd9d0b120b16f1"),
            (
                r"C:\Program Files\Microsoft\EdgeWebView\Application\100\msedgewebview2.exe|Clash",
                "5ef15bc194023841ab431928",
            ),
        ] {
            assert_eq!(key(name), Some(format!("app.{hash}")));
        }
    }
    #[test]
    fn mode_defaults_and_browser_identity() {
        assert!(!fixed("chrome.exe", Mode::Normal).unwrap().default_on);
        assert!(fixed("chrome.exe", Mode::Game).unwrap().default_on);
        for mode in [Mode::Normal, Mode::Game] {
            for item in ["steam.exe", "codex.exe", "qq.exe", "deepseek harness.exe"] {
                assert!(fixed(item, mode).is_none());
            }
        }
        assert!(
            fixed("phoneexperiencehost.exe", Mode::Normal)
                .unwrap()
                .close
        );
        for mode in [Mode::Strong, Mode::Game] {
            assert!(!fixed("phoneexperiencehost.exe", mode).unwrap().close);
        }
        assert!(!matches_known("chrome", r"c:\elsewhere\chrome.exe"));
        assert!(matches_known(
            "chrome",
            r"c:\program files\google\chrome\application\chrome.exe"
        ));
        assert!(!matches_known(
            "msedge",
            r"c:\steamapps\microsoft\edge\application\msedge.exe"
        ));
        let desktop = fixed("chatgpt.exe", Mode::Strong).unwrap();
        assert_eq!(
            alias(
                r"c:\program files\windowsapps\openai.codex_1\app\chatgpt.exe",
                desktop.clone(),
                Mode::Strong
            )
            .key,
            "codex"
        );
        assert_eq!(
            alias(
                r"c:\program files\windowsapps\openai.chatgpt_1\app\chatgpt.exe",
                desktop,
                Mode::Strong
            )
            .key,
            "chatgpt"
        );
    }
    #[test]
    fn discovery_bounds() {
        let host = r"c:\tools\chrome\app.exe";
        assert!(bundled(host, r"c:\tools\chrome\resources\texthelper.exe"));
        assert!(bundled(
            host,
            r"c:\tools\chrome\helpers\language_server.exe"
        ));
        assert!(!bundled(host, r"c:\tools\chrome\resources\python.exe"));
        assert!(!bundled(
            host,
            r"c:\tools\chrome-secondary\resources\texthelper.exe"
        ));
        assert!(!bundled(host, r"c:\tools\chrome\otherapp.exe"));
        assert!(discover(r"c:\program files\radmin vpn\vpn.exe", true).is_none());
        assert!(discover(r"c:\windows\notepad.exe", true).is_none());
    }
}
use std::{path::Path, ptr::null};

#[derive(Clone, Debug)]
pub(super) struct Rule {
    pub component: bool,
    pub key: String,
    pub name: String,
    pub default_on: bool,
    pub close: bool,
    pub priority: bool,
}
const NEVER_PATH: &[&str] = &[
    "\\steamapps\\",
    "\\wegameapps\\",
    "\\epic games\\",
    "\\gog games\\",
    "\\xboxgames\\",
    "\\games\\",
    "\\game\\",
    "\\binaries\\win",
    "\\engine\\binaries\\",
    "\\anticheat\\",
    "\\easyanticheat\\",
    "\\riot games\\",
    "\\gamelauncher\\",
    "\\windows defender\\",
    "\\windows security\\",
    "\\common files\\",
    "\\windows kits\\",
    "\\microsoft\\edgewebview\\",
    "\\360\\",
    "\\360safe\\",
    "\\qihoo",
    "\\radmin",
    "\\clash",
    "\\famatech",
    "\\sogou",
    "\\nvidia corporation\\",
    "\\windowsapps\\microsoft.windows.",
    "\\programdata\\microsoft\\",
    "\\windivert\\",
    "\\wireguard\\",
    "\\vpn\\",
    "\\anti-cheat\\",
    "\\mihoyo\\",
    "\\wegame\\",
    "\\system volume information\\",
    "\\windowsapps\\microsoftwindows.",
    "\\blizzard entertainment\\",
];
const NEVER_NAME: &[&str] = &[
    "anticheat",
    "anti-cheat",
    "shipping",
    "game",
    "launcher",
    "battle.net",
    "overlay",
    "vpn",
    "clash",
    "proxy",
    "mihomo",
    "radmin",
    "famatech",
    "tunnel",
    "vmware",
    "virtualbox",
    "vmcompute",
    "antivirus",
    "security",
    "keeper",
    "crypt",
    "firewall",
    "defender",
    "safesvr",
    "sogou",
    "imebroker",
    "360tray",
    "360safe",
    "360sd",
    "safedog",
    "huorong",
    "hips",
    "password",
    "keepass",
    "bitwarden",
    "wintun",
    "tailscale",
    "zerotier",
    "wireguard",
    "accelerator",
    "driver",
    "远程",
    "游戏",
    "输入法",
    "安全",
    "管家",
    "防护",
    "加速器",
    "杀毒",
    "奇游",
    "uu加速",
    "installer",
    "setup",
    "update",
    "unins",
    "crash",
    "remotedesktop",
    "anydesk",
    "parsec",
    "sunlogin",
    "todesk",
    "rustdesk",
    "v2ray",
    "frpc",
    "openvpn",
    "sing-box",
    "xray",
    "anti_cheat",
];
const RESERVED: &[&str] = &[
    "system",
    "idle",
    "smss",
    "csrss",
    "lsass",
    "services",
    "svchost",
    "wininit",
    "winlogon",
    "explorer",
    "searchapp",
    "msedgewebview2",
    "powershell",
    "pwsh",
    "cmd",
    "conhost",
    "ctfmon",
    "rundll32",
    "dllhost",
    "taskmgr",
    "taskhostw",
    "runtimebroker",
    "msiexec",
    "qingzhou",
    "makeboat",
    "python",
    "pythonw",
    "java",
    "javaw",
    "wsl",
    "wslhost",
    "dotnet",
    "node",
    "node_repl",
    "ruby",
    "perl",
    "git",
    "ssh",
    "windowsterminal",
    "eac",
    "oobeshell",
    "applicationframehost",
    "devenv",
    "vtune",
    "obs",
    "obs32",
    "obs64",
    "oopz",
    "ts3client_win64",
    "multitip",
    "sgtool",
    "nvidia-smi",
    "ntebrowser",
    "ntewebbooster",
    "browser",
    "steamservice",
    "nvcontainer",
    "discordhookhelper",
    "adb",
    "ldplayer",
    "dnplayer",
    "emu64",
    "hd-player",
    "wermgr",
    "language_server",
    "webviewhost",
];
const HELPERS: &[&str] = &[
    "node.exe",
    "node_repl.exe",
    "msedgewebview2.exe",
    "browser.exe",
    "sogoucloud.exe",
    "sgtool.exe",
    "wpscloudsvr.exe",
    "wpscenter.exe",
    "wpsrenderer.exe",
    "wpscef.exe",
    "wpsnotify.exe",
    "qqbrowserweb.exe",
    "qqexternal.exe",
    "qtwebengineprocess.exe",
    "cefclient.exe",
    "cefsharp.browsersubprocess.exe",
    "webviewhost.exe",
];
fn harness(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().replace([' ', '-'], "").as_str(),
        "codex"
            | "gemini"
            | "cursor"
            | "claude"
            | "claudecode"
            | "chatgpt"
            | "deepseekharness"
            | "dsh"
            | "antigravity"
    )
}
pub(super) fn browser(k: &str) -> bool {
    matches!(k, "chrome" | "msedge" | "brave" | "firefox")
}
pub(super) fn fixed(exe: &str, mode: Mode) -> Option<Rule> {
    let key = exe.strip_suffix(".exe")?.replace(' ', "-");
    // title, normal default, game default, strong only, normal close permission
    let (name, normal, game, extra, close) = match key.as_str() {
        "phoneexperiencehost" => ("手机连接", true, true, false, true),
        "yourphone" => ("你的手机", true, true, false, false),
        "gethelp" => ("获取帮助", true, true, false, true),
        "windowsfeedbackhub" => ("反馈中心", true, true, false, false),
        "widgets" => ("小组件", true, true, false, false),
        "gamebar" => ("Xbox 游戏栏", false, false, false, false),
        "gamebarftserver" => ("游戏栏组件", false, false, false, false),
        "m365copilot" => ("Microsoft 365", true, true, false, false),
        "m365copilot_autostarter" => ("365 启动助手", true, true, false, false),
        "microsoft.officehub" => ("Office 主页", true, true, false, false),
        "msedge" => ("Microsoft Edge", true, true, false, false),
        "quark" => ("夸克", true, true, false, false),
        "chrome" => ("Chrome", false, true, false, false),
        "brave" => ("Brave", false, true, false, false),
        "firefox" => ("Firefox", false, true, false, false),
        "vivaldi" => ("Vivaldi", false, true, false, false),
        "opera" => ("Opera", false, true, false, false),
        "baidunetdisk" => ("百度网盘", false, true, false, false),
        "baidunetdiskhost" => ("网盘后台", false, true, false, false),
        "baidunetdiskunite" => ("网盘组件", false, true, false, false),
        "onedrive" => ("OneDrive", false, true, false, false),
        "wpscloudsvr" => ("WPS 云服务", false, true, false, false),
        "skypeapp" => ("Skype", false, true, false, false),
        "skypebackgroundhost" => ("Skype 后台", false, true, false, false),
        "microsoft.media.player" => ("媒体播放器", false, true, false, false),
        "music.ui" => ("Groove 音乐", false, true, false, false),
        "potplayermini64" => ("PotPlayer", false, true, false, false),
        "potplayermini" => ("PotPlayer 32 位", false, false, false, false),
        "bilibili" => ("哔哩哔哩", false, true, false, false),
        "vlc" => ("VLC 播放器", false, false, false, false),
        "spotify" => ("Spotify", false, false, false, false),
        "qwenworkcn" => ("千问", false, true, false, true),
        "cloudmusic" => ("网易云音乐", false, false, false, true),
        "qqmusic" => ("QQ 音乐", false, false, false, true),
        "kugou" => ("酷狗音乐", false, false, false, true),
        "360zip" => ("360 压缩", false, false, false, true),
        "360zipupdate" => ("压缩更新组件", true, true, false, false),
        "7zfm" => ("7-Zip 文件管理", false, false, false, false),
        "winrar" => ("WinRAR", false, false, false, false),
        "qq" => ("QQ", true, true, true, false),
        "wechat" => ("微信", true, true, true, false),
        "weixin" => ("微信", true, true, true, false),
        "chatgpt" => ("ChatGPT", true, true, true, false),
        "codex" => ("Codex", true, true, true, false),
        "antigravity" => ("Antigravity", true, true, true, false),
        "gemini" => ("Gemini", true, true, true, false),
        "deepseek-harness" => ("DeepSeek Harness", true, true, true, false),
        "steam" => ("Steam", true, true, true, false),
        "steamwebhelper" => ("Steam 网页", true, true, true, false),
        "wegame" => ("WeGame", true, true, true, false),
        "epicgameslauncher" => ("Epic 启动器", true, true, true, false),
        "wps" => ("WPS 文字", true, true, true, false),
        "wpp" => ("WPS 演示", true, true, true, false),
        "et" => ("WPS 表格", true, true, true, false),
        "wpspdf" => ("WPS PDF", true, true, true, false),
        "wpscenter" => ("WPS 首页", true, true, true, false),
        "winword" => ("Word", true, true, true, false),
        "excel" => ("Excel", true, true, true, false),
        "powerpnt" => ("PowerPoint", true, true, true, false),
        "code" => ("VS Code", true, true, true, false),
        "cursor" => ("Cursor", true, true, true, false),
        "discord" => ("Discord", true, true, true, false),
        "telegram" => ("Telegram", true, true, true, false),
        "feishu" => ("飞书", true, true, true, false),
        "dingtalk" => ("钉钉", true, true, true, false),
        "notion" => ("Notion", true, true, true, false),
        "obsidian" => ("Obsidian", true, true, true, false),
        _ => return None,
    };
    if extra && mode != Mode::Strong {
        return None;
    }
    Some(Rule {
        component: false,
        priority: harness(&key),
        key,
        name: name.into(),
        default_on: if mode == Mode::Normal { normal } else { game },
        close: mode == Mode::Normal && close,
    })
}

pub(super) fn local(path: &str) -> bool {
    let p = path.as_bytes();
    if p.len() < 4
        || !p[0].is_ascii_alphabetic()
        || &p[1..3] != br":\"
        || path.contains(r"\windows\")
    {
        return false;
    }
    let root = [p[0] as u16, 58, 92, 0];
    static WIN: OnceLock<String> = OnceLock::new();
    let win = WIN.get_or_init(|| {
        format!(
            "{}\\",
            std::env::var("SystemRoot")
                .unwrap_or_else(|_| r"C:\Windows".into())
                .to_ascii_lowercase()
        )
    });
    !path.starts_with(win.as_str()) && unsafe { GetDriveTypeW(root.as_ptr()) == 3 }
}
pub(super) fn matches_known(key: &str, path: &str) -> bool {
    if !local(path)
        || path
            .rsplit('\\')
            .next()
            .unwrap_or_default()
            .replace(' ', "-")
            != format!("{key}.exe")
    {
        return false;
    }
    if key == "wegame" {
        return path.ends_with(r"\wegame\wegame.exe");
    }
    if any(
        path,
        &[
            r"\steamapps\",
            r"\wegameapps\",
            r"\wegame\",
            r"\epic games\",
            r"\engine\binaries\",
            r"\anticheat\",
            r"\radmin",
            r"\famatech",
            r"\games\",
            r"\game\",
            r"\nvidia corporation\",
        ],
    ) {
        return false;
    }
    match key {
        "chrome" => path.ends_with(r"\google\chrome\application\chrome.exe"),
        "msedge" => path.ends_with(r"\microsoft\edge\application\msedge.exe"),
        "brave" => path.ends_with(r"\bravesoftware\brave-browser\application\brave.exe"),
        "firefox" => path.ends_with(r"\mozilla firefox\firefox.exe"),
        _ => true,
    }
}
pub(super) fn alias(path: &str, r: Rule, mode: Mode) -> Rule {
    if r.key == "chatgpt"
        && path.contains(r"\windowsapps\openai.codex_")
        && path.ends_with(r"\app\chatgpt.exe")
    {
        if let Some(c) = fixed("codex.exe", mode) {
            return c;
        }
    }
    r
}

#[link(name = "bcrypt")]
extern "system" {
    fn BCryptOpenAlgorithmProvider(
        algo: *mut Handle,
        name: *const u16,
        provider: *const u16,
        flags: u32,
    ) -> i32;
    fn BCryptHash(
        algo: Handle,
        secret: *const u8,
        len: u32,
        bytes: *const u8,
        n: u32,
        out: *mut u8,
        size: u32,
    ) -> i32;
    fn BCryptCloseAlgorithmProvider(algo: Handle, flags: u32) -> i32;
}
// Same watch key as .NET SHA256(UTF8(ToUpperInvariant(path)))[..12].
fn key(s: &str) -> Option<String> {
    let mut provider = 0;
    let algo: Vec<_> = "SHA256\0".encode_utf16().collect();
    let mut digest = [0u8; 32];
    let upper = s
        .chars()
        .map(|c| {
            let mut uc = c.to_uppercase();
            let first = uc.next().unwrap_or(c);
            if uc.next().is_none() {
                first
            } else {
                c
            }
        })
        .collect::<String>();
    unsafe {
        if BCryptOpenAlgorithmProvider(&mut provider, algo.as_ptr(), null(), 0) != 0 {
            return None;
        }
        let result = BCryptHash(
            provider,
            null(),
            0,
            upper.as_ptr(),
            upper.len() as u32,
            digest.as_mut_ptr(),
            32,
        );
        BCryptCloseAlgorithmProvider(provider, 0);
        if result != 0 {
            return None;
        }
    }
    let mut key = String::from("app.");
    for byte in &digest[..12] {
        use std::fmt::Write;
        write!(key, "{byte:02x}").ok()?;
    }
    Some(key)
}
fn excluded(path: &str, name: &str) -> bool {
    RESERVED.contains(&name)
        || matches!(name, "hungrydragon" | "好能吃的大肥龙")
        || any(path, NEVER_PATH)
        || any(name, NEVER_NAME)
}
pub(super) fn bundled(main: &str, child: &str) -> bool {
    let Some((folder, _)) = main.rsplit_once('\\') else {
        return false;
    };
    if folder.len() < 5
        || folder.ends_with(r"\program files")
        || folder.ends_with(r"\program files (x86)")
    {
        return false;
    }
    let Some(rel) = child
        .strip_prefix(folder)
        .and_then(|s| s.strip_prefix('\\'))
    else {
        return false;
    };
    let name = child
        .rsplit('\\')
        .next()
        .unwrap_or_default()
        .trim_end_matches(".exe");
    if any(child, NEVER_PATH) || (name != "language_server" && excluded(child, name)) {
        return false;
    }
    [r"resources\", r"helpers\", r"frameworks\"]
        .iter()
        .any(|s| rel.starts_with(s))
        || (!rel.contains('\\') && any(name, &["helper", "renderer", "webengine", "subprocess"]))
}
pub(super) fn helper(exe: &str) -> bool {
    HELPERS.contains(&exe)
        || ["helper.exe", "renderer.exe", "subprocess.exe"]
            .iter()
            .any(|end| exe.ends_with(end))
}
fn owner(tree: &Tree, pid: u32) -> Option<String> {
    for id in ancestors(tree, pid).skip(1).take(32) {
        let name = tree.get(&id)?.exe.strip_suffix(".exe")?;
        if any(
            name,
            &[
                "anticheat",
                "safemon",
                "360tray",
                "360safe",
                "security",
                "defender",
                "guard",
                "protect",
                "hips",
                "antivirus",
                "huorong",
                "safesvr",
                "radmin",
                "famatech",
                "safedog",
                "safety",
                "反作弊",
                "杀毒",
                "安全",
            ],
        ) {
            return None;
        }
        return Some(
            match name {
                "cmd" | "conhost" | "pwsh" | "powershell" | "node" | "node_repl" | "browser"
                | "msedgewebview2" | "language_server" | "python" | "pythonw" => continue,
                "deepseek harness" => "DSH",
                "clash-verge" => "Clash",
                "wegame" => "WeGame",
                "codex" => "Codex",
                "chatgpt" => "ChatGPT",
                "antigravity" => "Antigravity",
                "steam" => "Steam",
                "gemini" => "Gemini",
                "cursor" => "Cursor",
                "qq" => "QQ",
                "wps" => "WPS",
                other => other,
            }
            .into(),
        );
    }
    Some(String::new())
}
pub(super) fn component(tree: &Tree, pid: u32, path: &str) -> Option<Rule> {
    let exe = tree.get(&pid)?.exe.as_str();
    if !helper(exe)
        || !local(path)
        || path.rsplit('\\').next()? != exe
        || any(
            path,
            &[
                r"\360\",
                r"\360safe\",
                r"\qihoo",
                r"\anticheat",
                r"\easyanticheat",
                r"\windows defender\",
                r"\windows security\",
                r"\nvidia corporation\",
                r"\radmin",
                r"\famatech",
                r"\steamapps\",
                r"\wegameapps\",
                r"\games\",
                r"\game\",
                r"\epic games\",
                r"\antivirus",
                r"\huorong",
            ],
        )
    {
        return None;
    }
    let mut owner = owner(tree, pid)?;
    let name = match exe {
        "browser.exe" if path.ends_with(r"\wegame\qbblinktrial\browser.exe") => "网页组件",
        "msedgewebview2.exe" => {
            if !path.contains(r"\microsoft\edgewebview\application\") {
                return None;
            }
            "WebView2"
        }
        "sgtool.exe" | "sogoucloud.exe" => {
            if !path.contains(r"\sogouinput\") {
                return None;
            }
            owner = "搜狗".into();
            if exe == "sgtool.exe" {
                "工具组件"
            } else {
                "云组件"
            }
        }
        _ => {
            if any(path, NEVER_PATH) || any(exe, NEVER_NAME) {
                return None;
            }
            match exe {
                "node.exe" => "Node",
                "browser.exe" => "网页组件",
                _ => exe.trim_end_matches(".exe"),
            }
        }
    };
    if owner == "ChatGPT" && path.contains("codex") {
        owner = "Codex".into()
    }
    let priority = harness(&owner);
    let id = if priority && matches!(exe, "node.exe" | "node_repl.exe") {
        format!("runtime|{exe}|{owner}")
    } else {
        format!("{path}|{owner}")
    };
    Some(Rule {
        component: true,
        key: key(&id)?,
        name: if owner.is_empty() {
            name.into()
        } else {
            format!("{owner} · {name}")
        },
        priority,
        close: false,
        default_on: true,
    })
}

#[link(name = "version")]
extern "system" {
    fn GetFileVersionInfoSizeW(path: *const u16, handle: *mut u32) -> u32;
    fn GetFileVersionInfoW(path: *const u16, handle: u32, len: u32, out: *mut u8) -> i32;
    fn VerQueryValueW(data: *const u8, field: *const u16, out: *mut *const u16, n: *mut u32)
        -> i32;
}
fn branding(path: &str) -> Option<(String, String)> {
    let file: Vec<_> = path.encode_utf16().chain(Some(0)).collect();
    let mut handle = 0;
    let len = unsafe { GetFileVersionInfoSizeW(file.as_ptr(), &mut handle) };
    if !(8..=2_097_152).contains(&len) {
        return None;
    }
    let mut data = vec![0u8; len as usize];
    if unsafe { GetFileVersionInfoW(file.as_ptr(), 0, len, data.as_mut_ptr()) } == 0 {
        return None;
    }
    let query = |field: &str, bin: bool| {
        let field: Vec<_> = field.encode_utf16().chain(Some(0)).collect();
        let (mut ptr, mut n) = (null(), 0);
        if unsafe { VerQueryValueW(data.as_ptr(), field.as_ptr(), &mut ptr, &mut n) } == 0
            || ptr.is_null()
        {
            return None;
        }
        let size = if bin { n as usize / 2 } else { n as usize };
        if (ptr as usize) < data.as_ptr() as usize
            || !ptr.is_aligned()
            || size > data.len() / 2
            || (ptr as usize).checked_add(size * 2)? > (data.as_ptr() as usize + data.len())
        {
            return None;
        }
        Some(unsafe { std::slice::from_raw_parts(ptr, size) })
    };
    let tr = query(r"\VarFileInfo\Translation", true)?;
    if tr.len() < 2 {
        return None;
    }
    let field = |name: &str| {
        query(
            &format!(r"\StringFileInfo\{:04x}{:04x}\{name}", tr[0], tr[1]),
            false,
        )
        .map(|s| {
            String::from_utf16_lossy(s)
                .trim_end_matches('\0')
                .trim()
                .to_owned()
        })
        .unwrap_or_default()
    };
    Some((field("ProductName"), field("CompanyName")))
}
pub(super) fn discover(path: &str, framed: bool) -> Option<Rule> {
    let exe = path.rsplit('\\').next()?.strip_suffix(".exe")?;
    if !local(path) || excluded(path, exe) {
        return None;
    }
    let folder = Path::new(path).parent()?;
    if [
        "UnityPlayer.dll",
        "GameAssembly.dll",
        "steam_api.dll",
        "steam_api64.dll",
        "GodotSharp",
        r"Engine\Binaries",
        &format!("{exe}_Data"),
        &format!("{exe}.pck"),
    ]
    .iter()
    .any(|s| folder.join(s).exists())
    {
        return None;
    }
    let desktop = [
        r"resources\app.asar",
        r"resources\app\package.json",
        "Qt6Widgets.dll",
        "Qt5Widgets.dll",
    ]
    .iter()
    .any(|s| folder.join(s).is_file());
    let (product, company) = branding(path).unwrap_or_default();
    if any(&product.to_lowercase(), NEVER_NAME)
        || any(
            &company.to_lowercase(),
            &["antivirus", "cybersecurity", "nvidia", "qihoo", "famatech"],
        )
    {
        return None;
    }
    let named = !product.is_empty()
        && product.chars().count() < 48
        && !product.chars().any(char::is_control);
    let name = if named { product } else { exe.to_owned() };
    Some(Rule {
        component: false,
        key: key(path)?,
        priority: harness(&name),
        name,
        default_on: desktop || (framed && named && !company.is_empty()),
        close: false,
    })
}
