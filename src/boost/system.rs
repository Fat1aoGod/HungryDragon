//! Median machine readings and explicit, one-shot Windows requests.
//! Only a temporary copy of this process's own identity is used. No
//! persistent token changes, standby list purges, drivers or UAC prompts.
use super::*;
use std::ptr::null;

#[repr(C)]
#[derive(Default)]
struct Physical {
    size: u32,
    load: u32,
    total: u64,
    free: u64,
    other: [u64; 5],
}
#[repr(C)]
#[derive(Default)]
struct Request {
    count: u32,
    luid: [u32; 2],
    flags: u32,
}
#[link(name = "kernel32")]
extern "system" {
    fn GlobalMemoryStatusEx(data: *mut Physical) -> i32;
    fn GetCurrentThread() -> Handle;
    fn SetLastError(n: u32);
}
#[link(name = "advapi32")]
extern "system" {
    fn OpenThreadToken(thread: Handle, mask: u32, as_self: i32, tok: *mut Handle) -> i32;
    fn ImpersonateSelf(level: i32) -> i32;
    fn RevertToSelf() -> i32;
    fn LookupPrivilegeValueW(system: *const u16, name: *const u16, luid: *mut u32) -> i32;
    fn AdjustTokenPrivileges(
        token: Handle,
        disable_all: i32,
        settings: *const Request,
        size: u32,
        old: *mut u8,
        needed: *mut u32,
    ) -> i32;
}
#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: u32, pages: *mut u64, len: u32, actual: *mut u32) -> i32;
    fn NtSetSystemInformation(class: u32, command: *const u32, len: u32) -> i32;
}
pub fn available_mib() -> i64 {
    let mut slots = [0; 3];
    for (i, n) in slots.iter_mut().enumerate() {
        if i > 0 {
            thread::sleep(Duration::from_millis(55))
        }
        let mut memory = Physical {
            size: size_of::<Physical>() as u32,
            ..Default::default()
        };
        if unsafe { GlobalMemoryStatusEx(&mut memory) } == 0
            || memory.total == 0
            || memory.free > memory.total
        {
            return -1;
        }
        *n = (memory.free / MIB) as i64;
    }
    slots.sort_unstable();
    slots[1]
}
pub(super) fn modified() -> Option<u64> {
    let mut pages = [0u64; 22];
    let mut size = 0;
    // x64 Windows: 4KiB base pages. Require the exact expected ABI.
    if unsafe { NtQuerySystemInformation(80, pages.as_mut_ptr(), 176, &mut size) } != 0
        || size != 176
        || pages[2] > 268435456
    {
        return None;
    }
    Some(pages[2] * 4096)
}
pub(super) fn waiting(bytes: Option<u64>) -> String {
    match bytes {
        None => "待处理量未知".into(),
        Some(n) => format!("待处理 {} MB", n / MIB),
    }
}
pub(super) fn change(before: i64, after: i64) -> String {
    if before < 0 || after < 0 {
        return "整机可用内存未测得".into();
    }
    if before == after {
        return "整机可用内存持平".into();
    }
    format!("整机可用 {:+} MB", after - before)
}
struct Restore;
impl Drop for Restore {
    fn drop(&mut self) {
        unsafe {
            RevertToSelf();
        }
    }
}
fn request(command: u32) -> Result<(), String> {
    // The request runs only on an isolated short-lived worker thread.
    if cfg!(test) || !matches!(command, 2 | 3) {
        return Err("自检中，不执行整机请求".into());
    }
    let result = thread::Builder::new()
        .name("memory-request".into())
        .spawn(move || -> Option<i32> {
            let name: Vec<u16> = "SeProfileSingleProcessPrivilege\0".encode_utf16().collect();
            unsafe {
                if ImpersonateSelf(2) == 0 {
                    return None;
                }
                let _restore = Restore;
                let mut token = 0;
                if OpenThreadToken(GetCurrentThread(), 0x28, 1, &mut token) == 0 {
                    return None;
                }
                let token = Owned::checked(token)?;
                let mut settings = Request {
                    count: 1,
                    flags: 2,
                    ..Default::default()
                };
                if LookupPrivilegeValueW(null(), name.as_ptr(), settings.luid.as_mut_ptr()) == 0 {
                    return None;
                }
                SetLastError(0);
                if AdjustTokenPrivileges(
                    token.0,
                    0,
                    &settings,
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                ) == 0
                    || GetLastError() != 0
                {
                    return None;
                }
                Some(NtSetSystemInformation(80, &command, 4))
            }
        })
        .ok()
        .and_then(|t| t.join().ok())
        .flatten();
    match result {
        None => Err("当前权限不足，未执行请求".into()),
        Some(0) => Ok(()),
        Some(code) => Err(format!("Windows 未确认请求 0x{code:08X}")),
    }
}
pub(super) fn sweep() -> Result<(), String> {
    request(2)
}

fn decision(
    before: Option<u64>,
    first: Option<u64>,
    second: Option<u64>,
) -> Result<(), &'static str> {
    let (Some(b), Some(f), Some(s)) = (before, first, second) else {
        return Err("待处理量未知，跳过写回");
    };
    if f.min(s).saturating_sub(b) < 256 * MIB {
        return Err("新增待处理不足 256 MB，跳过写回");
    }
    if f.saturating_sub(s) >= 64 * MIB {
        return Err("系统仍在写回，跳过额外请求");
    }
    Ok(())
}
pub(super) fn settle(before: Option<u64>, first: Option<u64>) -> String {
    if let Err(e) = decision(before, first, first) {
        return e.into();
    }
    thread::sleep(Duration::from_millis(1250));
    if let Err(e) = decision(before, first, modified()) {
        return e.into();
    }
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let Ok(mut last) = LAST.try_lock() else {
        return "已有写回请求".into();
    };
    if last.is_some_and(|at| at.elapsed() < Duration::from_secs(60)) {
        return "一分钟内已请求过写回".into();
    }
    *last = Some(Instant::now());
    match request(3) {
        Ok(()) => "系统已接受一次写回请求".into(),
        Err(e) => format!("写回未执行或未确认 · {e}"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writeback_needs_both_samples_and_small_natural_drop() {
        let b = Some(100 * MIB);
        assert!(decision(b, Some(356 * MIB), Some(356 * MIB)).is_ok());
        assert!(decision(b, Some(420 * MIB), Some(356 * MIB)).is_err());
        assert!(decision(b, Some(419 * MIB), Some(356 * MIB)).is_ok());
        assert!(decision(b, Some(355 * MIB), Some(500 * MIB)).is_err());
        assert!(decision(b, Some(600 * MIB), None).is_err());
        assert!(sweep().is_err());
        assert_eq!(size_of::<Physical>(), 64);
        assert_eq!(size_of::<Request>(), 16);
    }
}
