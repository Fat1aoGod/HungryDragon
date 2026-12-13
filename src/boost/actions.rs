//! One-shot process tickets and manual actions. An old scan never authorizes
//! a replacement process, a newly minimized window or an alternative mode.
use super::*;
use inventory::{eligible, same_session_members, single_minimized, status};
static RUNNING: Mutex<()> = Mutex::new(());
fn claim(c: &Candidate, mode: Mode) -> bool {
    !c.view_only && c.mode == mode && !c.consumed.swap(true, Ordering::AcqRel)
}
fn quiet(start: &Sample, end: &Sample, close: bool, quiet_browser: bool) -> bool {
    let dt = end.at.saturating_duration_since(start.at);
    if dt < Duration::from_millis(350) || dt > Duration::from_secs(6) {
        return false;
    }
    let (Some(cpu), Some(write), Some(writes), Some(read), Some(other)) = (
        end.cpu.checked_sub(start.cpu),
        end.io.write_bytes.checked_sub(start.io.write_bytes),
        end.io.writes.checked_sub(start.io.writes),
        end.io.read_bytes.checked_sub(start.io.read_bytes),
        end.io.other_bytes.checked_sub(start.io.other_bytes),
    ) else {
        return false;
    };
    if close {
        return cpu <= 160000 && write == 0 && writes == 0 && read.saturating_add(other) <= 16384;
    }
    cpu <= 320000
        && read <= 65536
        && other <= 65536
        && ((write == 0 && writes == 0) || (quiet_browser && write <= 4096 && writes <= 16))
}
struct Pending {
    t: Ticket,
    h: Owned,
    start: Sample,
}
impl Pending {
    fn capture(ctx: &Context, t: &Ticket, act: bool) -> Option<Self> {
        let h = ctx.open(t.pid, act)?;
        if image(h.0).as_ref() != Some(&t.path) {
            return None;
        }
        let start = Sample::read(h.0, t.birth)?;
        Some(Self {
            t: t.clone(),
            h,
            start,
        })
    }
    fn idle(&self, c: &Candidate, close: bool) -> Option<u64> {
        if !eligible(&self.t, c.mode) {
            return None;
        }
        let (blocked, calm) = status(&self.t, c.mode);
        if blocked {
            return None;
        }
        let after = Sample::read(self.h.0, self.t.birth)?;
        let quiet_now = if c.mode == Mode::Strong && !close {
            self.start.quiet(&after, c.priority)
        } else {
            quiet(&self.start, &after, close, calm && policy::browser(&c.key))
        };
        if !quiet_now || unsafe { WaitForSingleObject(self.h.0, 0) } != WAIT_TIMEOUT {
            return None;
        }
        resident(self.h.0)
    }
}
struct Job {
    c: Candidate,
    handles: Vec<Pending>,
    can_close: bool,
}
fn prepare(ctx: &Context, prior: &Candidate, now: &Candidate, exit_only: bool) -> Option<Job> {
    let can_close = prior.mode == Mode::Normal
        && prior.can_close
        && prior.close.is_some()
        && prior.close == now.close
        && now.can_close
        && prior.members == now.members
        && prior.tickets.len() == prior.members.len();
    if exit_only && !can_close {
        return None;
    }
    let mut handles = Vec::new();
    for t in &prior.tickets {
        if !now
            .tickets
            .iter()
            .any(|cur| cur.pid == t.pid && cur.birth == t.birth && cur.path == t.path)
        {
            continue;
        }
        if let Some(p) = Pending::capture(ctx, t, !exit_only) {
            handles.push(p)
        }
    }
    if handles.is_empty() {
        return None;
    }
    let can_close = can_close && handles.len() == prior.members.len();
    if exit_only && !can_close {
        return None;
    }
    Some(Job {
        c: now.clone(),
        handles,
        can_close,
    })
}
fn background(c: &Candidate, tree: &Tree, scene: &Scene) -> bool {
    if c.mode != Mode::Strong
        && !policy::browser(&c.key)
        && c.members.iter().any(|id| scene.visible.contains(id))
    {
        return false;
    }
    !c.members.iter().any(|&id| scene.blocks(tree, id))
}
// Only post WM_CLOSE to the same enabled, minimized top-level window.
// Requesting closure never grants termination rights to the handle.
fn request_close<'a>(j: &'a Job, sid: u32, preserve: u32) -> Option<(&'a Pending, u64)> {
    if !j.can_close
        || j.c.mode != Mode::Normal
        || !j.handles.iter().all(|p| p.idle(&j.c, true).is_some())
    {
        return None;
    }
    let tree = processes()?;
    if same_session_members(&tree, sid, &j.c.key)? != j.c.members {
        return None;
    }
    let mut scene = Scene::get(preserve)?;
    let (pid, w) = j.c.close?;
    if single_minimized(&scene, &j.c.members) != Some((pid, w)) {
        return None;
    }
    let p = j.handles.iter().find(|p| p.t.pid == pid)?;
    let before = p.idle(&j.c, true)?;
    scene.active.insert(foreground()?);
    if !background(&j.c, &tree, &scene) {
        return None;
    }
    let mut owner = 0;
    unsafe {
        if IsWindowVisible(w) == 0
            || IsIconic(w) == 0
            || IsWindowEnabled(w) == 0
            || GetWindow(w, 4) != 0
            || GetForegroundWindow() == w
            || GetWindowThreadProcessId(w, &mut owner) == 0
            || owner != pid
            || WaitForSingleObject(p.h.0, 0) != WAIT_TIMEOUT
            || PostMessageW(w, 0x10, 0, 0) == 0
        {
            return None;
        }
    }
    Some((p, before))
}
pub fn exit_chosen(candidate: Candidate, preserve: u32) -> Option<bool> {
    if cfg!(test) || !candidate.can_close || !claim(&candidate, Mode::Normal) {
        return None;
    }
    let _lock = RUNNING.try_lock().ok()?;
    let ctx = Context::new()?;
    let now = scan_mode(preserve, Mode::Normal)
        .into_iter()
        .find(|c| c.key == candidate.key)?;
    let j = prepare(&ctx, &candidate, &now, true)?;
    thread::sleep(Duration::from_millis(680));
    let (p, _) = request_close(&j, ctx.session, preserve)?;
    Some(unsafe { WaitForSingleObject(p.h.0, 1100) } == 0)
}

fn blank() -> Report {
    Report {
        before_mib: -1,
        after_mib: -1,
        delay_ms: 10000,
        ..Default::default()
    }
}
fn stop(text: &str) -> Report {
    Report {
        message: text.into(),
        ..blank()
    }
}
fn delay(at: Instant) -> u64 {
    10000u64.saturating_sub(at.elapsed().as_millis() as u64)
}
fn protect(t: &Ticket) {
    if let Ok(mut lock) = COOLDOWN.get_or_init(Default::default).lock() {
        lock.insert((t.pid, t.birth), Instant::now());
    }
}
fn refilled(before: u64, initial: u64, current: u64) -> bool {
    let initial_drop = before.saturating_sub(initial);
    let kept = before.saturating_sub(current);
    kept <= before / 5 || kept <= initial_drop * 2 / 5
}

// Background work only ever takes a query/quota handle. No close path,
// global sweep, disk flush or permanent working-set limits.
pub(super) fn auto_choice(c: &Candidate, picks: &std::collections::BTreeMap<String, bool>) -> bool {
    !c.view_only
        && picks
            .get(&c.key.to_lowercase())
            .copied()
            .unwrap_or(c.default_on)
        && (c.priority
            || policy::browser(&c.key)
            || matches!(
                c.key.as_str(),
                "steamwebhelper"
                    | "wegame"
                    | "epicgameslauncher"
                    | "quark"
                    | "opera"
                    | "vivaldi"
                    | "wechat"
                    | "weixin"
                    | "qq"
                    | "discord"
                    | "telegram"
                    | "dingtalk"
                    | "feishu"
                    | "widgets"
                    | "phoneexperiencehost"
                    | "m365copilot"
            ))
}
pub(super) fn relieve(
    preserve: u32,
    mode: Mode,
    picks: &std::collections::BTreeMap<String, bool>,
    ranks: &HashMap<Ticket, u64>,
    budget: &adaptive::Budget,
    epoch: u64,
) {
    if cfg!(test) || !budget.current(epoch) {
        return;
    }
    let Some(ctx) = Context::new() else { return };
    let groups = scan_mode(preserve, mode);
    let mut plan = vec![];
    for c in groups.iter().filter(|c| auto_choice(c, picks)) {
        for t in &c.tickets {
            if let Some(&score) = ranks.get(t) {
                // Prefer idle AI tools and, in a game, launcher web processes.
                let weight = if budget.game.is_some() && c.key == "steamwebhelper" {
                    3
                } else if c.priority {
                    2
                } else {
                    1
                };
                if eligible(t, mode) && !status(t, mode).0 {
                    plan.push((score * weight, c, t));
                }
            }
        }
    }
    plan.sort_unstable_by_key(|(rank, _, _)| std::cmp::Reverse(*rank));
    let pending = plan
        .into_iter()
        .take(budget.count * 2)
        .filter_map(|(_, c, t)| Some((c, Pending::capture(&ctx, t, true)?)))
        .collect::<Vec<_>>();
    if pending.is_empty() {
        return;
    }
    thread::sleep(Duration::from_millis(610));
    let mut changes = vec![];
    {
        let Ok(_guard) = RUNNING.try_lock() else {
            return;
        };
        let Some(tree) = processes() else { return };
        for (c, p) in &pending {
            if changes.len() >= budget.count || !budget.current(epoch) {
                break;
            }
            let Some(before) = p.idle(c, false) else {
                continue;
            };
            let Some(sample) = Sample::read(p.h.0, p.t.birth) else {
                continue;
            };
            if before < budget.min_bytes
                || !quiet(&p.start, &sample, false, false)
                || !tree.contains_key(&p.t.pid)
            {
                continue;
            }
            let Some(mut scene) = Scene::get(preserve) else {
                break;
            };
            let Some(fg) = foreground() else { break };
            scene.active.insert(fg);
            if scene.visible.contains(&p.t.pid)
                || (!(policy::browser(&c.key) || c.priority)
                    && c.members.iter().any(|id| scene.visible.contains(id)))
                || !background(c, &tree, &scene)
                || epoch != adaptive::auto_epoch()
            {
                continue;
            }
            if unsafe {
                WaitForSingleObject(p.h.0, 0) == WAIT_TIMEOUT && EmptyWorkingSet(p.h.0) != 0
            } {
                changes.push((c, p, before));
            }
        }
    }
    if changes.is_empty() {
        return;
    }
    thread::sleep(Duration::from_millis(850));
    let mut report = blank();
    let mut bytes = 0i64;
    for (c, p, before) in changes {
        let Some(after) = resident(p.h.0) else {
            continue;
        };
        if unsafe { WaitForSingleObject(p.h.0, 0) } != WAIT_TIMEOUT {
            continue;
        }
        if refilled(before, after, after) {
            protect(&p.t)
        }
        bytes += before as i64 - after as i64;
        report
            .follow
            .push((c.name.clone(), p.t.clone(), before, after));
    }
    report.saved_mib = bytes / MIB as i64;
    adaptive::record_auto(&report, budget.game.is_some());
}
pub fn run(
    items: &[Candidate],
    preserve: u32,
    mode: Mode,
    mut progress: impl FnMut(&str),
) -> Report {
    if cfg!(test) {
        return stop("自检中，不处理后台");
    }
    let Ok(_lock) = RUNNING.try_lock() else {
        return stop("正在加速，请稍候");
    };
    let Some(ctx) = Context::new() else {
        return stop("无法核对当前用户");
    };
    progress("核对后台与前台保护");
    let mut seen = HashSet::new();
    let wanted = items
        .iter()
        .filter(|c| claim(c, mode) && seen.insert(c.key.clone()))
        .collect::<Vec<_>>();
    if wanted.is_empty() {
        return stop("没有可处理的后台，请刷新列表");
    }
    let mut result = blank();
    result.skipped = wanted.iter().map(|c| c.tickets.len()).sum();
    let current = scan_mode(preserve, mode);
    let mut jobs = Vec::new();
    let mut notes = vec![match mode {
        Mode::Strong => "强力模式 · 保留程序",
        Mode::Game => "游戏模式 · 只回收内存",
        Mode::Normal => "普通模式 · 按勾选处理",
    }
    .to_string()];
    let before_queue = (mode == Mode::Strong).then(system::modified).flatten();
    for c in wanted {
        if let Some(job) = current
            .iter()
            .find(|n| n.key == c.key)
            .and_then(|n| prepare(&ctx, c, n, false))
        {
            jobs.push(job)
        } else {
            notes.push(format!("{}  已跳过 · 窗口或身份变化", c.name))
        }
    }
    if jobs.is_empty() {
        result.message = "没有可处理的空闲后台".into();
        result.detail = notes.join("\n");
        return result;
    }
    progress("采样 CPU 与读写活动");
    thread::sleep(Duration::from_millis(610));
    result.before_mib = available_mib();
    let at = Instant::now();
    let mut changes = Vec::new();
    for j in &jobs {
        let c = &j.c;
        progress(&format!("检查并处理 · {}", c.name));
        if let Some((p, before)) = request_close(j, ctx.session, preserve) {
            changes.push((&c.key, p, before, true));
            continue;
        }
        let Some(tree) = processes() else { break };
        if mode != Mode::Strong
            && same_session_members(&tree, ctx.session, &c.key).as_ref() != Some(&c.members)
        {
            continue;
        }
        let Some(mut scene) = Scene::get(preserve) else {
            break;
        };
        let mut checked = Instant::now();
        for p in &j.handles {
            if checked.elapsed() >= Duration::from_millis(32) {
                let Some(next) = Scene::get(preserve) else {
                    break;
                };
                scene = next;
                checked = Instant::now();
            }
            let Some(before) = p.idle(c, false) else {
                continue;
            };
            if before
                < if mode == Mode::Strong {
                    2 * MIB
                } else {
                    4 * MIB
                }
            {
                continue;
            }
            let Some(fg) = foreground() else { break };
            scene.active.insert(fg);
            if !background(c, &tree, &scene) {
                break;
            }
            if !tree.contains_key(&p.t.pid)
                || mode != Mode::Strong
                    && policy::browser(&c.key)
                    && scene.windows.contains(&p.t.pid)
                    && c.members.iter().any(|id| scene.visible.contains(id))
            {
                continue;
            }
            if mode == Mode::Strong {
                // The child-only fixture exercises this exact quota request.
                if let Some(resident) = trim(p.h.0, p.t.birth, &p.start, c.priority) {
                    changes.push((&c.key, p, resident, false));
                }
            } else if unsafe {
                WaitForSingleObject(p.h.0, 0) == WAIT_TIMEOUT && EmptyWorkingSet(p.h.0) != 0
            } {
                changes.push((&c.key, p, before, false));
            }
        }
    }
    progress("核对实际可用内存");
    if !changes.is_empty() {
        thread::sleep(Duration::from_millis(850))
    }
    result.after_mib = available_mib();
    let mut saved = 0i64;
    for j in &jobs {
        let mut sum = 0i64;
        let mut done = 0;
        let mut status = String::new();
        for &(key, p, before, requested) in &changes {
            if key != &j.c.key {
                continue;
            }
            let live = unsafe { WaitForSingleObject(p.h.0, 0) };
            if requested {
                if live == 0 {
                    result.closed += 1;
                    sum += before as i64;
                    status.push_str(" · 已退出");
                } else {
                    result.pending += 1;
                    status.push_str(" · 已请求退出，待确认")
                }
            } else {
                if live != WAIT_TIMEOUT {
                    continue;
                }
                let Some(after) = resident(p.h.0) else {
                    continue;
                };
                result.trimmed += 1;
                sum += before as i64 - after as i64;
                if refilled(before, after, after) {
                    protect(&p.t)
                }
                result
                    .follow
                    .push((j.c.name.clone(), p.t.clone(), before, after));
            }
            done += 1;
        }
        saved += sum;
        result.skipped = result.skipped.saturating_sub(done);
        notes.push(if done == 0 {
            format!("{}  已跳过 · 活跃、受保护或状态变化", j.c.name)
        } else {
            format!(
                "{}  {done} 个进程 · 占用 {:+.1} MB{status}",
                j.c.name,
                -(sum as f64) / MIB as f64
            )
        });
    }
    result.saved_mib = saved / MIB as i64;
    if mode == Mode::Strong && result.trimmed > 0 {
        let msg = if saved >= 256 * MIB as i64 {
            progress("检查系统待写回内存");
            let msg = system::settle(before_queue, system::modified());
            result.after_mib = available_mib();
            msg
        } else {
            "回收不足 256 MB，跳过写回".into()
        };
        notes.insert(1, msg);
    }
    if result.closed + result.pending + result.trimmed == 0 {
        result.message = "没有可处理的空闲后台".into()
    }
    notes.push(format!(
        "回收 {} 个 · 退出 {} 个 · 待确认 {} 个 · 跳过 {} 个",
        result.trimmed, result.closed, result.pending, result.skipped
    ));
    notes.push(system::change(result.before_mib, result.after_mib));
    notes.push("整机可用内存也受其他程序影响。".into());
    result.detail = notes.join("\n");
    result.delay_ms = delay(at);
    result
}
pub fn whole(mode: Mode, mut progress: impl FnMut(&str)) -> Report {
    if cfg!(test) {
        return stop("自检中，不执行整机回收");
    }
    let Ok(_guard) = RUNNING.try_lock() else {
        return stop("已有加速任务，请稍候");
    };
    progress("核对整机可用内存");
    let before = available_mib();
    if before < 0 {
        return stop("未获取可用内存，已取消");
    }
    let waiting = system::modified();
    progress("请求 Windows 整机回收");
    let at = Instant::now();
    if let Err(e) = system::sweep() {
        return stop(&e);
    }
    thread::sleep(Duration::from_millis(1300));
    let first = system::modified();
    let write = if mode == Mode::Game {
        "游戏档跳过写回".into()
    } else {
        progress("检查系统待写回内存");
        system::settle(waiting, first)
    };
    let after = available_mib();
    let detail=format!("整机回收 · 未关闭程序\n{write}\n回收前可用 {before} MB · {}\n回收后可用 {after} MB · {}\n{}\n待处理量不计入可用内存增量。",system::waiting(waiting),system::waiting(first),system::change(before,after));
    Report {
        whole: true,
        before_mib: before,
        after_mib: after,
        detail,
        delay_ms: delay(at),
        ..blank()
    }
}
pub fn review(report: &Report) -> String {
    let mut summary = system::change(report.before_mib, available_mib());
    if report.whole {
        return format!("{summary} · {}", system::waiting(system::modified()));
    }
    if report.follow.is_empty() {
        return summary;
    }
    let Some(ctx) = Context::new() else {
        return format!("{summary}\n无法复核进程身份");
    };
    let mut groups = std::collections::BTreeMap::new();
    let mut protected = std::collections::BTreeSet::new();
    let (mut n, mut keep, mut back) = (0, 0i64, 0i64);
    for (name, t, before, initial) in &report.follow {
        let Some(h) = ctx.open(t.pid, false) else {
            continue;
        };
        if image(h.0).as_ref() != Some(&t.path) || times(h.0).map(|x| x.0) != Some(t.birth) {
            continue;
        }
        let Some(now) = resident(h.0) else { continue };
        if unsafe { WaitForSingleObject(h.0, 0) } != WAIT_TIMEOUT {
            continue;
        }
        n += 1;
        keep += *before as i64 - now as i64;
        back += now as i64 - *initial as i64;
        *groups.entry(name).or_insert(0i64) += now as i64 - *before as i64;
        if refilled(*before, *initial, now) {
            protect(t);
            protected.insert(name.as_str());
        }
    }
    if n > 0 {
        summary.push_str(&format!(
            "\n{n} 个进程复测 · 占用 {:+.1} MB",
            -(keep as f64) / MIB as f64
        ));
        if back > 0 {
            summary.push_str(&format!(" · 期间回升 {:.1} MB", back as f64 / MIB as f64))
        }
    }
    if !protected.is_empty() {
        summary.push_str(&format!(
            "\n回升保护 3 分钟 · {}",
            protected.into_iter().collect::<Vec<_>>().join("、")
        ))
    }
    if n < report.follow.len() {
        summary.push_str(&format!(
            "\n{} 个进程已退出或无法核对",
            report.follow.len() - n
        ))
    }
    for (name, delta) in groups {
        summary.push_str(&format!("\n{name}  {:+.1} MB", delta as f64 / MIB as f64))
    }
    summary
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rebound_thresholds() {
        assert!(refilled(100, 20, 68));
        assert!(!refilled(100, 20, 67));
        assert!(refilled(100, 81, 81));
        assert!(refilled(100, 100, 102));
    }
    #[test]
    fn close_is_stricter_than_trim() {
        let a = Sample {
            cpu: 0,
            io: Io::default(),
            at: Instant::now(),
        };
        let mut b = Sample {
            cpu: 160000,
            io: Io::default(),
            at: a.at + Duration::from_millis(700),
        };
        assert!(quiet(&a, &b, true, false));
        b.io.writes = 1;
        assert!(!quiet(&a, &b, true, true));
        assert!(!quiet(&a, &b, false, false));
        assert!(quiet(&a, &b, false, true));
        b.io.write_bytes = 4097;
        assert!(!quiet(&a, &b, false, true));
    }
    #[test]
    fn consumed_ticket_and_mode_binding() {
        let c = Candidate {
            badge: String::new(),
            category: String::new(),
            view_only: false,
            icon_path: String::new(),
            key: "k".into(),
            default_on: false,
            can_close: false,
            held: 0,
            name: String::new(),
            mib: 0,
            count: 0,
            tickets: vec![],
            close: None,
            priority: false,
            mode: Mode::Normal,
            consumed: Arc::new(AtomicBool::new(false)),
            members: vec![],
        };
        let clone = c.clone();
        let mut app = c.clone();
        app.key = "chrome".into();
        app.default_on = true;
        let mut prefs = std::collections::BTreeMap::new();
        assert!(auto_choice(&app, &prefs));
        prefs.insert("chrome".to_string(), false);
        assert!(!auto_choice(&app, &prefs));
        app.priority = true;
        assert!(!auto_choice(&app, &prefs));
        app.view_only = true;
        prefs.clear();
        assert!(!auto_choice(&app, &prefs));
        assert!(!claim(&clone, Mode::Game));
        assert!(claim(&c, Mode::Normal));
        assert!(!claim(&clone, Mode::Normal));
        assert!(!whole(Mode::Strong, |_| {}).whole);
    }
}
