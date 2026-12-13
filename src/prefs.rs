use crate::{band::Options, boost::Mode, win::wide};
use std::{collections::BTreeMap, fs, path::PathBuf, ptr::null_mut};
pub const MODES: [Mode; 3] = [Mode::Normal, Mode::Game, Mode::Strong];
pub fn label(m: Mode) -> &'static str {
    match m {
        Mode::Normal => "普通",
        Mode::Game => "游戏",
        Mode::Strong => "强力",
    }
}
pub fn idx(m: Mode) -> usize {
    MODES.iter().position(|i| *i == m).unwrap()
}
#[derive(Clone)]
pub struct Prefs {
    pub opt: Options,
    pub mode: Mode,
    pub sets: [BTreeMap<String, bool>; 3],
    pub startup: bool,
    pub adaptive: bool,
    extra: Vec<String>,
}
pub fn home() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Qingzhou"))
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            opt: Options::default(),
            mode: Mode::Strong,
            sets: Default::default(),
            startup: false,
            adaptive: true,
            extra: vec![],
        }
    }
}
impl Prefs {
    pub fn load() -> Self {
        let mut p = home()
            .and_then(|d| fs::read_to_string(d.join("options.ini")).ok())
            .map(|s| Self::parse(&s))
            .unwrap_or_default();
        p.startup = enabled();
        p
    }
    fn parse(s: &str) -> Self {
        let mut p = Self::default();
        let mut game = false;
        let mut deep = true;
        let mut had_deep = false;
        for line in s.trim_start_matches('\u{feff}').lines() {
            let Some((key, v)) = line.split_once('=') else {
                continue;
            };
            let o = &mut p.opt;
            let b = v == "1";
            let n = v.parse::<i32>().ok();
            match key {
                "ball" => o.orb = b,
                "speed" => o.speed = b,
                "snap" => o.snap = b,
                "hideFull" => o.hide_full = b,
                "dragon" => o.dragon = b,
                "trayPet" => o.pet = b,
                "embedded" => o.embedded = b,
                "adaptive" => p.adaptive = b,
                "opacity" => o.opacity = n.unwrap_or(95).clamp(45, 100),
                "size" => o.size = n.unwrap_or(126).clamp(84, 204),
                "x" => o.x = n.unwrap_or(i32::MIN),
                "y" => o.y = n.unwrap_or(i32::MIN),
                "game" => game = b,
                "deep" => {
                    deep = b;
                    had_deep = true
                }
                "picks" | "deepPicks" | "gamePicks" => {
                    let set = &mut p.sets[if key == "picks" {
                        0
                    } else if key == "gamePicks" {
                        1
                    } else {
                        2
                    }];
                    for pick in v.split(',') {
                        if pick.len() > 1 && pick.starts_with(['+', '-']) {
                            set.insert(pick[1..].to_lowercase(), pick.starts_with('+'));
                        }
                    }
                }
                _ => p.extra.push(line.to_owned()),
            }
        }
        p.mode = if game {
            Mode::Game
        } else if deep {
            Mode::Strong
        } else {
            Mode::Normal
        };
        if !had_deep {
            for i in 0..2 {
                for (k, v) in p.sets[i].clone() {
                    if !v {
                        p.sets[2].insert(k, v);
                    }
                }
            }
        }
        if p.sets[2].get("chatgpt") == Some(&false) {
            p.sets[2].entry("codex".into()).or_insert(false);
        }
        p
    }
    fn format(&self) -> String {
        let o = &self.opt;
        let coord = |i: i32| {
            if i == i32::MIN {
                "NaN".to_string()
            } else {
                i.to_string()
            }
        };
        let mut lines: Vec<String> = vec![];
        for (key, b) in [
            ("ball", o.orb),
            ("speed", o.speed),
            ("snap", o.snap),
            ("hideFull", o.hide_full),
            ("dragon", o.dragon),
            ("trayPet", o.pet),
            ("embedded", o.embedded),
            ("adaptive", self.adaptive),
            ("game", self.mode == Mode::Game),
            ("deep", self.mode == Mode::Strong),
        ] {
            lines.push(format!("{key}={}", b as u8));
        }
        for (k, v) in [
            ("opacity", o.opacity),
            ("size", o.size),
            ("x", o.x),
            ("y", o.y),
        ] {
            lines.push(format!("{k}={}", coord(v)))
        }
        for (i, k) in ["picks", "gamePicks", "deepPicks"].iter().enumerate() {
            lines.push(format!(
                "{k}={}",
                self.sets[i]
                    .iter()
                    .filter(|(name, _)| !name.contains([',', '\n', '\r']))
                    .map(|(name, &on)| format!("{}{name}", if on { '+' } else { '-' }))
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
        lines.extend_from_slice(&self.extra);
        lines.join("\r\n") + "\r\n"
    }
    pub fn save(&self) -> std::io::Result<()> {
        let base = home().ok_or_else(|| std::io::Error::other("LOCALAPPDATA"))?;
        fs::create_dir_all(&base)?;
        let temp = base.join("options.ini.rust-new");
        fs::write(&temp, self.format())?;
        fs::rename(temp, base.join("options.ini"))
    }
    pub fn choose(&mut self, k: &str, on: bool) {
        self.sets[idx(self.mode)].insert(k.to_lowercase(), on);
    }
    pub fn toggle_startup(&mut self) -> bool {
        let old = enabled();
        let name = wide(NAME);
        let sub = wide(RUN);
        let cmd = wide(&command());
        unsafe {
            if old {
                RegDeleteKeyValueW(USER, sub.as_ptr(), name.as_ptr());
            } else {
                RegSetKeyValueW(
                    USER,
                    sub.as_ptr(),
                    name.as_ptr(),
                    1,
                    cmd.as_ptr() as _,
                    (2 * cmd.len()) as u32,
                );
            }
        }
        self.startup = enabled();
        self.startup != old
    }
}
const NAME: &str = "QingzhouToolbox";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const USER: isize = 0x80000001u32 as i32 as isize;
#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(
        h: isize,
        sub: *const u16,
        name: *const u16,
        flags: u32,
        kind: *mut u32,
        buf: *mut u8,
        n: *mut u32,
    ) -> i32;
    fn RegSetKeyValueW(
        h: isize,
        sub: *const u16,
        name: *const u16,
        kind: u32,
        buf: *const u8,
        n: u32,
    ) -> i32;
    fn RegDeleteKeyValueW(h: isize, sub: *const u16, name: *const u16) -> i32;
}
pub fn string(root: isize, sub: &str, name: &str) -> String {
    let mut a = [0u16; 2048];
    let mut n = 4096;
    if unsafe {
        RegGetValueW(
            root,
            wide(sub).as_ptr(),
            wide(name).as_ptr(),
            2,
            null_mut(),
            a.as_mut_ptr() as _,
            &mut n,
        )
    } != 0
    {
        return String::new();
    }
    String::from_utf16_lossy(&a[..a.iter().position(|&k| k == 0).unwrap_or(a.len())])
}
fn command() -> String {
    format!(
        "\"{}\" --ball",
        std::env::current_exe().unwrap_or_default().display()
    )
}
pub fn enabled() -> bool {
    string(USER, RUN, NAME).eq_ignore_ascii_case(&command())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefs_33_roundtrip() {
        let mut p=Prefs::parse("\u{feff}ball=0\r\nx=2825\r\ny=1271\r\nopacity=75\r\npicks=+QwenWorkCN\r\ngame=0\r\ndeep=1\r\ndeepPicks=-Codex\r\nmisc=x");
        assert_eq!(p.mode, Mode::Strong);
        assert!(p.adaptive);
        p.adaptive = false;
        p.mode = Mode::Game;
        p.choose("Codex", true);
        let q = Prefs::parse(&p.format());
        assert_eq!(p.opt, q.opt);
        assert_eq!(q.opt.opacity, 75);
        assert_eq!(p.sets, q.sets);
        assert!(q.sets[0]["qwenworkcn"] && q.sets[1]["codex"] && !q.sets[2]["codex"]);
        assert_eq!(q.mode, Mode::Game);
        assert!(!q.adaptive);
        assert!(q.format().contains("misc=x"));
    }
}
