//! Presentation-only view of the ordinary scan. Read-only rows never contain
//! actionable process tickets. Totals here are working set, not private pages.
use super::*;
use std::collections::BTreeMap;
const SYSTEM: &[&str] = &[
    "idle",
    "system",
    "registry",
    "csrss",
    "smss",
    "services",
    "lsass",
    "winlogon",
    "wininit",
    "svchost",
    "fontdrvhost",
    "dwm",
    "sihost",
    "explorer",
    "taskhostw",
    "tasklist",
    "taskmgr",
    "conhost",
    "ctfmon",
    "runtimebroker",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "shellhost",
    "searchhost",
    "searchapp",
    "searchui",
    "searchindexer",
    "searchprotocolhost",
    "textinputhost",
    "inputapp",
    "lockapp",
    "dllhost",
    "spoolsv",
    "applicationframehost",
    "systemsettings",
    "sgrmbroker",
    "compattelrunner",
    "audiodg",
    "securityhealthsystray",
    "securityhealthservice",
    "systemsettingsbroker",
    "backgroundtaskhost",
    "smartscreen",
    "wudfhost",
    "useroobebroker",
    "winlogonui",
    "nvidia-smi",
    "nvcontainer",
    "nvdisplay.container",
    "igfxem",
    "igfxhk",
    "igfxtray",
    "taskhost",
    "wermgr",
    "werfault",
    "wmiprvse",
    "unsecapp",
    "rundll32",
];
fn display(key: &str) -> String {
    match key {
        "chrome" => "Chrome",
        "msedge" => "Microsoft Edge",
        "firefox" => "Firefox",
        "brave" => "Brave",
        "vivaldi" => "Vivaldi",
        "opera" => "Opera",
        "quark" => "夸克",
        "qq" => "QQ",
        "wechat" => "微信",
        "weixin" => "微信",
        "telegram" => "Telegram",
        "discord" => "Discord",
        "tim" => "TIM",
        "spotify" => "Spotify",
        "cloudmusic" => "网易云音乐",
        "qqmusic" => "QQ 音乐",
        "vlc" => "VLC",
        "potplayermini64" => "PotPlayer",
        "potplayermini" => "PotPlayer",
        "bilibili" => "哔哩哔哩",
        "steam" => "Steam",
        "wegame" => "WeGame",
        "epicgameslauncher" => "Epic Games 启动器",
        _ => return format!("{key}.exe"),
    }
    .into()
}
fn ignore(key: &str) -> bool {
    key.trim().is_empty()
        || SYSTEM.contains(&key)
        || key.contains("radmin")
        || key.starts_with("rvrvpn")
        || key.starts_with("rvcontrolsvc")
        || key.starts_with("famatech")
}
#[derive(Default)]
struct ViewGroup {
    bytes: u64,
    count: usize,
    path: String,
}
fn other_item(key: String, row: ViewGroup, mode: Mode) -> Candidate {
    Candidate {
        key: format!("view.{key}"),
        name: display(&key),
        mib: (row.bytes + MIB / 2) / MIB,
        count: row.count,
        held: 0,
        can_close: false,
        default_on: false,
        view_only: true,
        category: OTHER.into(),
        badge: "仅查看".into(),
        icon_path: row.path,
        priority: false,
        mode,
        consumed: Arc::new(AtomicBool::new(true)),
        members: vec![],
        tickets: vec![],
        close: None,
    }
}
fn others(list: &[Candidate], mode: Mode) -> Vec<Candidate> {
    let (Some(session_id), Some(tree)) = (session(process::id()), processes()) else {
        return vec![];
    };
    let mut skip = HashSet::new();
    for c in list {
        skip.insert(c.key.clone());
        for t in &c.tickets {
            if let Some(name) = t
                .path
                .rsplit('\\')
                .next()
                .and_then(|exe| exe.strip_suffix(".exe"))
            {
                skip.insert(name.to_string());
            }
        }
    }
    let mut other = HashMap::<String, ViewGroup>::new();
    for (pid, p) in tree {
        let Some(key) = p.exe.strip_suffix(".exe") else {
            continue;
        };
        if pid == process::id()
            || pid <= 4
            || ignore(key)
            || skip.contains(key)
            || session(pid) != Some(session_id)
        {
            continue;
        }
        let Some(h) =
            Owned::checked(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) })
        else {
            continue;
        };
        let n = size_of::<Memory>() as u32;
        let mut mem = Memory {
            size: n,
            ..Default::default()
        };
        if unsafe { GetProcessMemoryInfo(h.0, &mut mem, n) } == 0 || mem.current == 0 {
            continue;
        }
        let row = other.entry(key.into()).or_default();
        row.count += 1;
        row.bytes = row.bytes.saturating_add(mem.current as u64);
        if row.path.is_empty() {
            row.path = image(h.0).unwrap_or_default()
        }
    }
    let mut rows = other.into_iter().collect::<Vec<_>>();
    rows.sort_by(|a, b| b.1.bytes.cmp(&a.1.bytes).then(a.0.cmp(&b.0)));
    rows.into_iter()
        .take(7)
        .map(|(k, v)| other_item(k, v, mode))
        .collect()
}
const PRIORITY: &str = "AI 工具 · 优先回收";
const PICKED: &str = "之前勾选";
const OPTIONAL: &str = "可选程序";
const OTHER: &str = "其他应用 · 含共享内存";
pub fn group_panel(items: &mut [Candidate], mode: Mode, picks: &BTreeMap<String, bool>) {
    let default = match mode {
        Mode::Strong => "后台应用 · 只回收内存",
        Mode::Game => "游戏时回收",
        Mode::Normal => "建议加速",
    };
    for c in items.iter_mut() {
        let choice = picks.get(&c.key).copied();
        c.category = if c.view_only {
            OTHER
        } else if !choice.unwrap_or(c.default_on) {
            OPTIONAL
        } else if c.priority {
            PRIORITY
        } else if choice.is_some() {
            PICKED
        } else {
            default
        }
        .into();
    }
    // A second pass with saved picks may merge initially separate groups.
    // Restore original rank and memory order inside each new section.
    items.sort_by_key(|c| {
        (
            match c.category.as_str() {
                PRIORITY => 0,
                PICKED => 1,
                OPTIONAL => 3,
                OTHER => 4,
                _ => 2,
            },
            c.key != "codex",
            !c.priority,
            std::cmp::Reverse(c.mib),
        )
    });
}
pub fn panel_scan(preserve: u32, mode: Mode) -> Vec<Candidate> {
    let mut items = scan_mode(preserve, mode);
    items.extend(others(&items, mode));
    group_panel(&mut items, mode, &BTreeMap::new());
    items
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_only_rows_hold_no_action_authority() {
        let mode = Mode::Strong;
        let row = other_item(
            "steam".into(),
            ViewGroup {
                bytes: 10 * MIB,
                count: 3,
                path: String::new(),
            },
            mode,
        );
        assert!(row.view_only && row.tickets.is_empty() && row.close.is_none() && !row.can_close);
        assert!(!row.default_on && row.consumed.load(Ordering::Relaxed));
        assert_eq!(row.name, "Steam");
        for key in [
            "svchost",
            "nvcontainer",
            "radminvpn",
            "rvrvpnsvc",
            "rvcontrolsvc",
            "famatechsvc",
        ] {
            assert!(ignore(key))
        }
        let mut rows = [row];
        group_panel(
            &mut rows,
            mode,
            &BTreeMap::from([("view.steam".into(), true)]),
        );
        assert_eq!(rows[0].category, OTHER);
    }
    #[test]
    fn picks_override_defaults() {
        let mode = Mode::Game;
        let mut rows = (0..5)
            .map(|i| {
                let mut c = other_item(i.to_string(), ViewGroup::default(), mode);
                c.view_only = i == 4;
                c.default_on = i > 0;
                c.priority = i == 3;
                c
            })
            .collect::<Vec<_>>();
        group_panel(&mut rows, mode, &BTreeMap::from([("view.2".into(), true)]));
        assert_eq!(
            rows.iter().map(|c| c.category.as_str()).collect::<Vec<_>>(),
            vec![PRIORITY, PICKED, "游戏时回收", OPTIONAL, OTHER]
        );
    }
}
