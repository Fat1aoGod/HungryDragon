//! Grouped discovery and low-rate activity history. No process handles,
//! window titles, command lines or file names are retained in trends.
use super::*;
use policy::Rule;
struct Row {
    ticket: Ticket,
    sample: Sample,
    bytes: u64,
    faults: u32,
}
impl Row {
    fn read(ctx: &Context, pid: u32, exe: &str) -> Option<Self> {
        let h = ctx.open(pid, false)?;
        let path = image(h.0)?;
        if path.rsplit('\\').next()? != exe {
            return None;
        }
        let birth = times(h.0)?.0;
        let sample = Sample::read(h.0, birth)?;
        let (bytes, faults) = footprint(h.0)?;
        Some(Self {
            ticket: Ticket { pid, birth, path },
            sample,
            bytes,
            faults,
        })
    }
}
struct Trend {
    sample: Sample,
    bytes: u64,
    busy: Option<Instant>,
    heavy: Option<Instant>,
    quiet: f64,
    streak: usize,
}
impl Trend {
    fn first(sample: Sample, bytes: u64, active: bool) -> Self {
        Self {
            busy: active.then_some(sample.at + Duration::from_secs(12)),
            heavy: None,
            sample,
            bytes,
            quiet: 0.0,
            streak: 0,
        }
    }
    fn update(&mut self, latest: Sample, bytes: u64, active: bool) {
        let now = latest.at;
        if self.sample.at >= now {
            return;
        }
        let old = std::mem::replace(&mut self.sample, latest);
        let elapsed = (now - old.at).as_secs_f64();
        let growth = bytes.saturating_sub(self.bytes) as f64 / elapsed / MIB as f64;
        self.bytes = bytes;
        if active {
            self.busy = Some(now + Duration::from_secs(12))
        }
        if active || !(1.0..=15.0).contains(&elapsed) {
            self.quiet = 0.;
            self.streak = 0;
            return;
        }
        let rate = |a: u64, b: u64| {
            b.checked_sub(a)
                .map_or(f64::INFINITY, |n| n as f64 / elapsed)
        };
        let cpu = rate(old.cpu, self.sample.cpu) / 10000.;
        let read = rate(old.io.read_bytes, self.sample.io.read_bytes);
        let write = rate(old.io.write_bytes, self.sample.io.write_bytes);
        let other = rate(old.io.other_bytes, self.sample.io.other_bytes);
        if cpu > 440. || read + write > 16. * MIB as f64 || write > 2. * MIB as f64 || growth > 16.
        {
            self.heavy = Some(now + Duration::from_secs(8));
        }
        if cpu > 25. || read + write + other > 131072. || write > 32768. || growth > 1. {
            self.busy = Some(now + Duration::from_secs(12));
        }
        if cpu <= 10. && read + write + other <= 16384. && write <= 4096. && growth <= 0.25 {
            self.quiet += elapsed;
            self.streak += 1;
        } else {
            self.quiet = 0.;
            self.streak = 0;
        }
    }
    fn state(&self, now: Instant, mode: Mode) -> (bool, bool) {
        let busy = self.busy.is_some_and(|t| now < t);
        let held = if mode == Mode::Strong {
            self.heavy.is_some_and(|t| now < t)
        } else {
            busy
        };
        (
            held,
            !busy
                && self.streak >= 2
                && self.quiet >= 10.
                && now.saturating_duration_since(self.sample.at) <= Duration::from_secs(15),
        )
    }
}
static TRENDS: OnceLock<Mutex<HashMap<(u32, u64), Trend>>> = OnceLock::new();
pub(super) fn status(t: &Ticket, mode: Mode) -> (bool, bool) {
    if held(t.pid, t.birth) {
        return (true, false);
    }
    let Some(trends) = TRENDS.get() else {
        return (false, false);
    };
    let Ok(tg) = trends.lock() else {
        return (true, false);
    };
    tg.get(&(t.pid, t.birth))
        .map_or((false, false), |v| v.state(Instant::now(), mode))
}

#[derive(Clone)]
struct Cache {
    birth: u64,
    path: String,
    at: Instant,
    rule: Rule,
}
static CACHE: OnceLock<Mutex<HashMap<u32, Cache>>> = OnceLock::new();
struct Group {
    rule: Rule,
    rows: Vec<Row>,
}
type Groups = HashMap<String, Group>;
fn add(groups: &mut Groups, rule: Rule, row: Row) {
    groups
        .entry(rule.key.clone())
        .or_insert_with(|| Group {
            rule,
            rows: Vec::new(),
        })
        .rows
        .push(row);
}
fn groups(ctx: &Context, tree: &Tree, scene: &Scene, mode: Mode) -> Option<Groups> {
    let deep = mode == Mode::Strong;
    let mut cache = CACHE.get_or_init(Default::default).lock().ok()?;
    cache.retain(|pid, _| tree.contains_key(pid));
    let mut groups = Groups::new();
    let mut roots: HashMap<u32, (u64, Rule, String)> = HashMap::new();
    let mut auto = HashMap::new();
    let mut files = HashSet::new();
    for (&pid, p) in tree {
        let known = policy::fixed(&p.exe, mode);
        if known.is_none() && (!deep || (!scene.apps.contains(&pid) && !cache.contains_key(&pid))) {
            continue;
        }
        let Some(row) = Row::read(ctx, pid, &p.exe) else {
            continue;
        };
        let t = &row.ticket;
        let rule = if let Some(r) = known {
            if !policy::matches_known(&r.key, &t.path) {
                continue;
            }
            policy::alias(&t.path, r, mode)
        } else {
            let prior = cache
                .get(&pid)
                .filter(|c| c.birth == t.birth && c.path == t.path);
            if !scene.apps.contains(&pid) && prior.is_none() {
                continue;
            }
            let r = if let Some(c) = prior.filter(|c| c.at.elapsed() < Duration::from_secs(60)) {
                c.rule.clone()
            } else {
                let Some(rule) = policy::discover(
                    &t.path,
                    scene.framed.contains(&pid) || prior.is_some_and(|c| c.rule.default_on),
                ) else {
                    continue;
                };
                cache.insert(
                    pid,
                    Cache {
                        birth: t.birth,
                        path: t.path.clone(),
                        at: Instant::now(),
                        rule: rule.clone(),
                    },
                );
                rule
            };
            auto.insert(t.path.clone(), r.clone());
            files.insert(p.exe.clone());
            r
        };
        roots.insert(pid, (t.birth, rule.clone(), t.path.clone()));
        add(&mut groups, rule, row);
    }
    drop(cache);
    if !deep {
        return Some(groups);
    }
    for (&pid, p) in tree {
        if roots.contains_key(&pid) || !files.contains(&p.exe) {
            continue;
        }
        let Some(row) = Row::read(ctx, pid, &p.exe) else {
            continue;
        };
        let Some(r) = auto.get(&row.ticket.path) else {
            continue;
        };
        roots.insert(pid, (row.ticket.birth, r.clone(), row.ticket.path.clone()));
        add(&mut groups, r.clone(), row);
    }
    for _ in 0..4 {
        let old = roots.len();
        for (&pid, p) in tree {
            if scene.apps.contains(&pid) || roots.contains_key(&pid) {
                continue;
            }
            let Some((birth, rule, main)) = roots.get(&p.parent) else {
                continue;
            };
            let Some(row) = Row::read(ctx, pid, &p.exe) else {
                continue;
            };
            if row.ticket.birth < *birth || !policy::bundled(main, &row.ticket.path) {
                continue;
            }
            let born = row.ticket.birth;
            add(&mut groups, rule.clone(), row);
            roots.insert(pid, (born, rule.clone(), main.clone()));
        }
        if roots.len() == old {
            break;
        }
    }
    for (&pid, p) in tree {
        if roots.contains_key(&pid) || !policy::helper(&p.exe) {
            continue;
        }
        let Some(row) = Row::read(ctx, pid, &p.exe) else {
            continue;
        };
        if let Some(rule) = policy::component(tree, pid, &row.ticket.path) {
            add(&mut groups, rule, row)
        }
    }
    Some(groups)
}
pub(super) fn eligible(t: &Ticket, mode: Mode) -> bool {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        / 100
        + 116444736000000000;
    now.saturating_sub(t.birth as u128)
        >= if mode == Mode::Strong {
            150_000_000
        } else {
            300_000_000
        }
}
pub(super) fn same_session_members(t: &Tree, sid: u32, key: &str) -> Option<Vec<u32>> {
    let mut members = Vec::new();
    for (&pid, p) in t {
        if p.exe.strip_suffix(".exe") != Some(key) {
            continue;
        }
        let mut n = 0;
        if unsafe { ProcessIdToSessionId(pid, &mut n) } == 0 {
            return None;
        }
        if n == sid {
            members.push(pid)
        }
    }
    members.sort_unstable();
    Some(members)
}
pub(super) fn single_minimized(scene: &Scene, members: &[u32]) -> Option<(u32, Handle)> {
    if members.iter().any(|p| scene.visible.contains(p)) {
        return None;
    }
    let mut it = scene
        .minimized
        .iter()
        .filter(|(id, _)| members.contains(id));
    let &(pid, w) = it.next()?;
    if it.next().is_some() || unsafe { GetWindow(w, 4) != 0 || IsWindowEnabled(w) == 0 } {
        return None;
    }
    Some((pid, w))
}
fn collect_groups(
    preserve: u32,
    mode: Mode,
    mut watch: Option<&mut Vec<adaptive::Probe>>,
) -> Option<Vec<Candidate>> {
    let (ctx, tree, scene) = (Context::new()?, processes()?, Scene::get(preserve)?);
    let groups = groups(&ctx, &tree, &scene, mode)?;
    let mut list = Vec::new();
    let mut trends = watch
        .is_some()
        .then(|| TRENDS.get_or_init(Default::default).lock().ok())
        .flatten();
    if let Some(history) = &mut trends {
        history.retain(|_, v| v.sample.at.elapsed() < Duration::from_secs(50))
    }
    for (key, g) in groups {
        let deep = mode == Mode::Strong;
        let members = if deep {
            g.rows.iter().map(|s| s.ticket.pid).collect::<Vec<_>>()
        } else {
            let Some(ids) = same_session_members(&tree, ctx.session, &key) else {
                continue;
            };
            ids
        };
        let visible = members.iter().any(|id| scene.visible.contains(id));
        let split = !deep && visible && policy::browser(&key);
        let blocked =
            members.iter().any(|&id| scene.blocks(&tree, id)) || (!deep && visible && !split);
        if let Some(probes) = &mut watch {
            if let Some(history) = &mut trends {
                for row in g.rows {
                    let t = row.ticket;
                    let active = blocked || scene.visible.contains(&t.pid);
                    use std::collections::hash_map::Entry;
                    let trend = match history.entry((t.pid, t.birth)) {
                        Entry::Occupied(h) => {
                            let old = h.into_mut();
                            old.update(row.sample, row.bytes, active);
                            old
                        }
                        Entry::Vacant(h) => h.insert(Trend::first(row.sample, row.bytes, active)),
                    };
                    probes.push(adaptive::Probe {
                        t,
                        bytes: row.bytes,
                        faults: row.faults,
                        active: blocked,
                        // A browser window can be visible behind another app.
                        // Keep the focus guard for the entire group, but don't
                        // conflate that window with every idle child.
                        quiet: if active { 0.0 } else { trend.quiet },
                    });
                }
            }
            continue;
        }
        if blocked {
            continue;
        }
        let close = if g.rule.close && !split && g.rows.len() == members.len() {
            single_minimized(&scene, &members)
        } else {
            None
        };
        let icon_path = g
            .rows
            .iter()
            .max_by_key(|r| {
                let path = &r.ticket.path;
                if key == "codex"
                    && path.contains(r"\windowsapps\openai.codex_")
                    && path.ends_with(r"\app\chatgpt.exe")
                {
                    3
                } else if path
                    .rsplit('\\')
                    .next()
                    .and_then(|s| s.strip_suffix(".exe"))
                    .is_some_and(|x| x.replace(' ', "-") == key)
                {
                    2
                } else if scene.apps.contains(&r.ticket.pid) {
                    1
                } else {
                    0
                }
            })
            .map(|r| r.ticket.path.clone())
            .unwrap_or_default();
        let mut starting = 0;
        let mut candidate = Candidate {
            badge: String::new(),
            category: String::new(),
            view_only: false,
            icon_path,
            key,
            default_on: g.rule.default_on,
            can_close: close.is_some(),
            held: 0,
            name: g.rule.name,
            mib: 0,
            count: 0,
            tickets: Vec::new(),
            close,
            priority: g.rule.priority,
            mode,
            consumed: Arc::new(AtomicBool::new(false)),
            members,
        };
        for row in g.rows {
            if split && scene.windows.contains(&row.ticket.pid) {
                continue;
            }
            if !eligible(&row.ticket, mode) {
                starting += 1;
                candidate.held += 1;
            } else if status(&row.ticket, mode).0 {
                candidate.held += 1
            }
            candidate.count += 1;
            candidate.mib += row.bytes;
            candidate.tickets.push(row.ticket);
        }
        if candidate.count > 0 {
            candidate.badge = if starting == candidate.count {
                "启动中"
            } else if candidate.can_close {
                "可关闭"
            } else if g.rule.component {
                "组件"
            } else if split {
                "仅后台"
            } else if candidate.key.starts_with("app.") {
                "自动发现"
            } else if candidate.priority {
                "优先"
            } else {
                "只回收"
            }
            .into();
            candidate.mib = (candidate.mib + MIB / 2) / MIB;
            list.push(candidate)
        }
    }
    let rank = |c: &Candidate| {
        if c.key == "codex" {
            2
        } else {
            u8::from(c.priority)
        }
    };
    list.sort_by(|a, b| {
        rank(b)
            .cmp(&rank(a))
            .then(b.mib.cmp(&a.mib))
            .then(a.name.cmp(&b.name))
    });
    Some(list)
}
pub fn scan_mode(preserve: u32, mode: Mode) -> Vec<Candidate> {
    collect_groups(preserve, mode, None).unwrap_or_default()
}
pub(super) fn observe(preserve: u32) -> Option<Vec<adaptive::Probe>> {
    static WATCH: Mutex<Option<Instant>> = Mutex::new(None);
    let Ok(mut last) = WATCH.try_lock() else {
        return None;
    };
    if last.is_some_and(|t| t.elapsed() < Duration::from_millis(4500)) {
        return None;
    }
    *last = Some(Instant::now());
    let mut probes = Vec::new();
    collect_groups(preserve, Mode::Strong, Some(&mut probes))?;
    Some(probes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the local interactive desktop"]
    fn inspect_read_only() {
        let _ = observe(0);
        for mode in [Mode::Normal, Mode::Game, Mode::Strong] {
            let start = Instant::now();
            let items = scan_mode(0, mode);
            let mut observed = HashSet::new();
            let mut groups = HashSet::new();
            for item in &items {
                assert!(groups.insert(&item.key));
                assert_eq!(item.count, item.tickets.len());
                assert!(item.held <= item.count);
                assert!(mode == Mode::Normal || !item.can_close);
                for t in &item.tickets {
                    assert_ne!(t.pid, process::id());
                    assert!(observed.insert(t.pid));
                }
            }
            println!(
                "{mode:?} {} groups {} identities in {:?}",
                groups.len(),
                observed.len(),
                start.elapsed()
            );
        }
    }
    #[test]
    fn trend_busy_and_heavy_have_independent_expiry() {
        let at = Instant::now();
        let sample = |s, cpu| Sample {
            cpu,
            io: Io::default(),
            at: at + Duration::from_secs(s),
        };
        let mut t = Trend::first(sample(0, 0), MIB, false);
        t.update(sample(5, 0), MIB, false);
        t.update(sample(10, 0), MIB, false);
        assert_eq!(
            t.state(at + Duration::from_secs(11), Mode::Game),
            (false, true)
        );
        t.update(sample(15, 30_000_000), MIB, false);
        assert_eq!(
            t.state(at + Duration::from_secs(18), Mode::Strong),
            (true, false)
        );
        assert_eq!(
            t.state(at + Duration::from_secs(24), Mode::Strong),
            (false, false)
        );
        assert_eq!(
            t.state(at + Duration::from_secs(24), Mode::Normal),
            (true, false)
        );
    }
}
