//! A foreground hint for the automatic strategy only. Fullscreen and
//! always-on-top flags still protect windows but do not identify a game.
use super::*;

fn game_window(class: &str, path: &str) -> bool {
    let class = class.to_ascii_lowercase();
    let path = path.to_ascii_lowercase();
    let Some(exe) = path
        .rsplit('\\')
        .next()
        .and_then(|n| n.strip_suffix(".exe"))
    else {
        return false;
    };
    if class.starts_with("chrome_widgetwin")
        || matches!(class.as_str(), "mozillawindowclass" | "#32770")
        || path.contains(r"\epic games\launcher\")
        || matches!(
            exe,
            "explorer"
                | "steam"
                | "steamwebhelper"
                | "wegame"
                | "galaxyclient"
                | "chrome"
                | "msedge"
                | "firefox"
                | "brave"
                | "vlc"
                | "mpv"
                | "unity"
        )
        || any(
            exe,
            &[
                "launcher",
                "overlay",
                "editor",
                "crashreport",
                "potplayer",
                "mpc-hc",
            ],
        )
    {
        return false;
    }
    matches!(
        class.as_str(),
        "unitywndclass" | "unrealwindow" | "valve001" | "grcwindow" | "godot"
    ) || (exe.ends_with("-shipping") && path.contains(r"\binaries\win"))
        || any(
            &path,
            &[
                r"\steamapps\common\",
                r"\wegameapps\",
                r"\gog games\",
                r"\xboxgames\",
                r"\epic games\",
            ],
        )
}

pub(super) fn foreground_game() -> Option<u32> {
    let mut pid = 0;
    let mut class = [0u16; 128];
    unsafe {
        let w = GetForegroundWindow();
        if w == 0
            || IsWindowVisible(w) == 0
            || IsIconic(w) != 0
            || GetWindowThreadProcessId(w, &mut pid) == 0
            || pid <= 4
            || pid == process::id()
        {
            return None;
        }
        let len = GetClassNameW(w, class.as_mut_ptr(), class.len() as i32);
        if len <= 0 {
            return None;
        }
        let h = Owned::checked(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid))?;
        let name = String::from_utf16_lossy(&class[..len as usize]);
        let mut current = 0;
        (game_window(&name, &image(h.0)?)
            && GetForegroundWindow() == w
            && GetWindowThreadProcessId(w, &mut current) != 0
            && current == pid)
            .then_some(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::game_window;

    #[test]
    fn engine_or_install_location() {
        assert!(game_window("UnityWndClass", r"D:\示例\Game.exe"));
        assert!(game_window("UnrealWindow", r"D:\示例\Client.exe"));
        assert!(game_window("SDL_app", r"D:\SteamApps\Common\X\X.exe"));
        assert!(game_window(
            "Custom",
            r"D:\X\Binaries\Win64\X-Win64-Shipping.exe"
        ));
    }

    #[test]
    fn media_shell_browsers_and_launchers_are_not_games() {
        assert!(!game_window("GLFW30", r"D:\video\player.exe"));
        assert!(!game_window("SDL_app", r"D:\tools\vlc.exe"));
        assert!(!game_window("CabinetWClass", r"C:\Windows\explorer.exe"));
        assert!(!game_window(
            "Chrome_WidgetWin_1",
            r"D:\SteamApps\Common\X\ui.exe"
        ));
        assert!(!game_window(
            "UnrealWindow",
            r"D:\Epic Games\Launcher\EpicGamesLauncher.exe"
        ));
        assert!(!game_window("SDL_app", r"D:\Steam\steam.exe"));
        assert!(!game_window("UI", r"D:\SteamApps\Common\X\launcher.exe"));
    }
}
