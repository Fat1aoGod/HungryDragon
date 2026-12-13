//! A small in-memory scorecard, fed by the existing desktop observer.
//! No handles, persisted application list, quotas or per-process timers.
use super::*;
use std::{collections::BTreeMap, sync::atomic::AtomicU64};

static EPOCH: AtomicU64 = AtomicU64::new(0);
pub fn cancel_auto() {
    EPOCH.fetch_add(1, Ordering::SeqCst);
}
pub fn auto_epoch() -> u64 {
    EPOCH.load(Ordering::SeqCst)
}

pub(super) struct Probe {
    pub t: Ticket,
    pub bytes: u64,
    pub faults: u32,
    pub active: bool,
    pub quiet: f64,
}
const WINDOW: Duration = Duration::from_secs(120);
const GAP: Duration = Duration::from_secs(20);
struct Trial {
    batch: u64,
    at: Instant,
    before: u64,
    initial: u64,
    faults: Option<u32>,
    name: String,
}

#[derive(Default)]
struct Feedback {
    samples: u32,
    rebound: u64, // per mille
    retry: Option<Instant>,
    trial: Option<Trial>,
}
impl Feedback {
    fn hold(&mut self, now: Instant, seconds: u64) {
        let until = now + Duration::from_secs(seconds);
        self.retry = Some(self.retry.map_or(until, |old| old.max(until)));
    }
    fn finish(&mut self, trial: &Trial, probe: &Probe, now: Instant) -> bool {
        let freed = trial.before.saturating_sub(trial.initial);
        // A negligible immediate result isn't a useful denominator.
        if freed < 4 * MIB {
            self.hold(now, 300);
            return false;
        }
        let regain = probe.bytes.saturating_sub(trial.initial).min(freed);
        let ratio = regain * 1000 / freed;
        self.rebound = if self.samples == 0 {
            ratio
        } else {
            (self.rebound * 7 + ratio * 3 + 5) / 10
        };
        self.samples = self.samples.saturating_add(1);
        let pause = self.samples >= 3 && self.rebound >= 700;
        // PageFaultCount includes soft faults. Only use a burst as a reason
        // to wait longer, never as a disk I/O or latency measurement.
        let churn = trial
            .faults
            .and_then(|start| probe.faults.checked_sub(start))
            .is_some_and(|delta| u64::from(delta) >= (freed / 8192).max(4096));
        if pause {
            self.hold(now, 1800);
        } else if ratio >= 600 || churn {
            self.hold(now, 300);
        }
        pause
    }
    fn rank(&self, bytes: u64, now: Instant) -> u64 {
        if self.trial.is_some() || self.retry.is_some_and(|t| t > now) {
            return 0;
        }
        let bounce = if self.samples == 0 {
            300
        } else {
            self.rebound.min(950)
        };
        bytes * (1000 - bounce) / 1000
    }
}

struct Batch {
    id: u64,
    at: Instant,
    total: usize,
    valid: usize,
    paused: usize,
    groups: BTreeMap<String, i64>,
    headline: String,
    done: bool,
}
impl Batch {
    fn summary(&self) -> String {
        let mut s = self.headline.clone();
        if !self.done {
            s.push_str(" · 等待 2 分钟复测");
        } else {
            if self.valid != 0 {
                let diff = self.groups.values().sum::<i64>() as f64 / MIB as f64;
                s.push_str(&format!(
                    "\n2 分钟后 · {} 个进程占用 {diff:+.1} MB",
                    self.valid
                ));
                for (name, delta) in &self.groups {
                    s.push_str(&format!("\n{name}  {:+.1} MB", *delta as f64 / MIB as f64));
                }
            }
            if self.valid != self.total {
                s.push_str(&format!(
                    "\n{} 个已切回、退出或采样中断，未计入",
                    self.total - self.valid
                ));
            }
            if self.paused > 0 {
                s.push_str(&format!(
                    "\n{} 个频繁回升，自动回收暂停 30 分钟",
                    self.paused
                ));
            }
        }
        s
    }
}

#[derive(Default)]
struct Book {
    seq: u64,
    feedback: HashMap<Ticket, Feedback>,
    last: [Option<Batch>; 2], // manual, automatic
    previous: Option<Instant>,
    pressure: Gate,
}
impl Book {
    fn record(&mut self, r: &Report, auto: bool, reason: &str, now: Instant) {
        let slot = usize::from(auto);
        if r.whole {
            // A global sweep would contaminate every pending comparison.
            for entry in self.feedback.values_mut() {
                entry.trial = None;
            }
        }
        if r.follow.is_empty() {
            if !auto {
                self.last[slot] = None;
            }
            return;
        }
        self.seq += 1;
        let mut names = std::collections::BTreeSet::new();
        for (name, t, before, initial) in &r.follow {
            let state = self.feedback.entry(t.clone()).or_default();
            state.hold(now, 180);
            state.trial = Some(Trial {
                batch: self.seq,
                at: now,
                before: *before,
                initial: *initial,
                faults: None,
                name: name.clone(),
            });
            names.insert(name.as_str());
        }
        let headline = if auto {
            format!(
                "{} · 自动回收 · {reason}\n{} · 占用 {:+} MB",
                crate::traffic::stamp(),
                names.into_iter().collect::<Vec<_>>().join("、"),
                -r.saved_mib
            )
        } else {
            "手动回收".into()
        };
        self.last[slot] = Some(Batch {
            id: self.seq,
            at: now,
            total: r.follow.len(),
            valid: 0,
            paused: 0,
            groups: BTreeMap::new(),
            headline,
            done: false,
        });
    }

    fn sample(&mut self, probes: &[Probe], now: Instant) {
        let gap = self
            .previous
            .replace(now)
            .is_some_and(|t| now.saturating_duration_since(t) > GAP);
        if gap {
            self.pressure.reset();
        }
        if self.feedback.is_empty() && self.last.iter().all(|b| b.as_ref().is_none_or(|b| b.done)) {
            return;
        }
        let seen = probes.iter().map(|p| (&p.t, p)).collect::<HashMap<_, _>>();
        self.feedback.retain(|t, state| {
            let Some(probe) = seen.get(t) else {
                return false;
            };
            let Some(mut trial) = state.trial.take() else {
                return true;
            };
            let elapsed = now.saturating_duration_since(trial.at);
            if (gap && elapsed > GAP) || probe.active || elapsed > WINDOW + GAP {
                return true;
            }
            if elapsed < WINDOW {
                trial.faults.get_or_insert(probe.faults);
                state.trial = Some(trial);
                return true;
            }
            let paused = state.finish(&trial, probe, now);
            if let Some(batch) = self.last.iter_mut().flatten().find(|b| b.id == trial.batch) {
                batch.valid += 1;
                batch.paused += usize::from(paused);
                *batch.groups.entry(trial.name).or_default() +=
                    probe.bytes as i64 - trial.before as i64;
            }
            true
        });
        for batch in self.last.iter_mut().flatten() {
            if now.saturating_duration_since(batch.at) >= WINDOW {
                batch.done = true;
            }
        }
    }
    fn notes(&self) -> (String, String) {
        let line = |slot: usize| {
            self.last[slot]
                .as_ref()
                .map_or_else(String::new, Batch::summary)
        };
        (line(0), line(1))
    }
}
static BOOK: OnceLock<Mutex<Book>> = OnceLock::new();
fn book() -> &'static Mutex<Book> {
    BOOK.get_or_init(Default::default)
}

pub fn record_manual(r: &Report) {
    if let Ok(mut b) = book().lock() {
        b.record(r, false, "", Instant::now());
    }
}

#[derive(Default)]
struct Gate {
    sustained: Option<(Option<u32>, Instant)>,
    next: Option<Instant>,
}
impl Gate {
    fn reset(&mut self) {
        self.sustained = None;
    }
    fn budget(&mut self, now: Instant, load: u32, game: Option<u32>) -> Option<Budget> {
        let entry = if game.is_some() { 72 } else { 82 };
        if load < entry || load > 100 {
            self.reset();
            return None;
        }
        let since = match self.sustained {
            Some((pid, t)) if pid == game => t,
            _ => {
                self.sustained = Some((game, now));
                now
            }
        };
        if self.next.is_some_and(|t| t > now)
            || now.saturating_duration_since(since) < Duration::from_secs(10)
        {
            return None;
        }
        let (count, min_mb, idle, interval) = if load >= 90 {
            (3, 64, 20., 20)
        } else if game.is_some() {
            (1, 96, 30., 45)
        } else {
            (2, 128, 45., 30)
        };
        self.next = Some(now + Duration::from_secs(interval));
        Some(Budget {
            count,
            min_bytes: min_mb * MIB,
            idle,
            game,
            entry: if load >= 90 { 90 } else { entry },
        })
    }
}

pub(super) struct Budget {
    pub count: usize,
    pub min_bytes: u64,
    idle: f64,
    pub game: Option<u32>,
    entry: u32,
}
impl Budget {
    pub fn current(&self, epoch: u64) -> bool {
        epoch == auto_epoch()
            && !crate::toolbox::busy()
            && !crate::toolbox::visible()
            && game::foreground_game() == self.game
            && load() >= self.entry
    }
    fn scores(&self, probes: Vec<Probe>, b: &Book, now: Instant) -> HashMap<Ticket, u64> {
        probes
            .into_iter()
            .filter(|p| !p.active && p.quiet >= self.idle && p.bytes >= self.min_bytes)
            .filter_map(|p| {
                let rank = b
                    .feedback
                    .get(&p.t)
                    .map_or(p.bytes * 7 / 10, |s| s.rank(p.bytes, now));
                (rank > 0).then_some((p.t, rank))
            })
            .collect()
    }
}
fn load() -> u32 {
    let m = crate::win::Memory::read();
    if m.total == 0 || m.free > m.total || m.load > 100 {
        0
    } else {
        m.load
    }
}

pub fn monitor(
    preserve: u32,
    mode: Mode,
    picks: Option<BTreeMap<String, bool>>,
    epoch: u64,
) -> (String, String) {
    let Some(probes) = inventory::observe(preserve) else {
        return book().lock().map(|b| b.notes()).unwrap_or_default();
    };
    let now = Instant::now();
    let level = if picks.is_some() && auto_epoch() == epoch {
        load()
    } else {
        0
    };
    let game = if level >= 72 {
        game::foreground_game()
    } else {
        None
    };
    let Ok(mut b) = book().lock() else {
        return Default::default();
    };
    b.sample(&probes, now);
    let Some(budget) = b.pressure.budget(now, level, game) else {
        return b.notes();
    };
    let ranks = budget.scores(probes, &b, now);
    if ranks.is_empty() {
        return b.notes();
    }
    drop(b);
    if let Some(picks) = picks {
        actions::relieve(preserve, mode, &picks, &ranks, &budget, epoch);
    }
    book().lock().map(|b| b.notes()).unwrap_or_default()
}
pub(super) fn record_auto(r: &Report, game: bool) {
    if let Ok(mut b) = book().lock() {
        b.record(
            r,
            true,
            if game { "游戏中" } else { "内存紧张" },
            Instant::now(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "50-second read-only observation on an interactive desktop"]
    fn desktop_dry_run() {
        let prefs = crate::prefs::Prefs::load();
        let mut latest = Vec::new();
        for i in 0..=10 {
            if i != 0 {
                thread::sleep(Duration::from_secs(5));
            }
            if let Some(rows) = inventory::observe(0) {
                latest = rows;
            }
        }
        let groups = scan_mode(0, prefs.mode);
        let picks = &prefs.sets[crate::prefs::idx(prefs.mode)];
        let selected = groups
            .iter()
            .filter(|c| actions::auto_choice(c, picks))
            .flat_map(|c| c.tickets.iter())
            .collect::<HashSet<_>>();
        let now = Instant::now();
        println!(
            "observed={} selected={} actual_load={}%",
            latest.len(),
            selected.len(),
            load()
        );
        assert!(!latest.is_empty());
        for (level, game) in [(82, None), (72, Some(1)), (90, None)] {
            let mut g = Gate::default();
            g.budget(now, level, game);
            let budget = g.budget(now + secs(10), level, game).unwrap();
            let mut ready = 0;
            let mut large = 0;
            for p in &latest {
                if selected.contains(&p.t) && !p.active && p.bytes >= budget.min_bytes {
                    large += 1;
                    if p.quiet >= budget.idle {
                        ready += 1;
                    }
                }
            }
            println!(
                "simulated_load={level}% large={large} quiet={ready} limit={}",
                budget.count
            );
        }
    }
    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }
    fn idle(pid: u32, mb: u64) -> Probe {
        Probe {
            t: Ticket {
                pid,
                birth: 100,
                path: r"c:\app\browser.exe".into(),
            },
            bytes: mb * MIB,
            faults: 0,
            active: false,
            quiet: 65.,
        }
    }
    fn report(p: &[Probe]) -> Report {
        let mut r = Report::default();
        for item in p {
            r.follow
                .push(("浏览器".into(), item.t.clone(), 220 * MIB, 20 * MIB));
        }
        r
    }
    #[test]
    fn separate_same_exe_and_back_off_after_three_bad_outcomes() {
        let mut now = Instant::now();
        let probes = [idle(31, 180), idle(32, 40)];
        let mut b = Book::default();
        for round in 1..=3 {
            b.sample(&probes, now);
            b.record(&report(&probes), true, "测试", now);
            for s in (5..120).step_by(5) {
                b.sample(&probes, now + secs(s));
            }
            assert!(b.notes().1.contains("等待"));
            b.sample(&probes, now + WINDOW);
            b.sample(&probes, now + secs(125));
            let bad = &b.feedback[&probes[0].t];
            let good = &b.feedback[&probes[1].t];
            assert_eq!((bad.samples, bad.rebound, good.rebound), (round, 800, 100));
            assert_eq!(bad.rank(200 * MIB, now + secs(600)) == 0, round == 3);
            assert!(good.rank(200 * MIB, now + secs(181)) > 0);
            assert_eq!(b.notes().1.contains("暂停 30 分钟"), round == 3);
            assert!(b.notes().1.contains("-220.0 MB"));
            assert!(bad.rank(200 * MIB, now + WINDOW + secs(1801)) > 0);
            now += secs(601);
        }
    }
    #[test]
    fn resumed_exited_reused_interrupted_or_retrimmed_do_not_taint_scores() {
        for case in 0..6 {
            let mut b = Book::default();
            let now = Instant::now();
            let mut probes = vec![idle(20, 190)];
            b.sample(&probes, now);
            b.record(&report(&probes), false, "", now);
            match case {
                0 => probes[0].active = true,
                1 => probes.clear(),
                2 => probes[0].t.birth += 1,
                3 => probes[0].t.path.push('x'),
                4 => b.record(&report(&probes), true, "测试", now + secs(60)),
                _ => {}
            }
            if case != 5 {
                for s in (5..120).step_by(5) {
                    b.sample(&probes, now + secs(s));
                    if case == 0 {
                        probes[0].active = false;
                    }
                }
            }
            b.sample(&probes, now + WINDOW);
            assert!(b.feedback.values().all(|v| v.samples == 0));
            assert!(b.notes().0.contains("未计入"));
        }
    }
    #[test]
    fn short_pressure_spike_and_game_switch_do_not_trigger() {
        let t = Instant::now();
        let mut g = Gate::default();
        assert!(g.budget(t, 72, None).is_none());
        assert!(g.budget(t + secs(3), 99, None).is_none());
        assert!(g.budget(t + secs(10), 50, None).is_none());
        assert!(g.budget(t + secs(15), 72, Some(42)).is_none());
        assert!(g.budget(t + secs(25), 72, Some(43)).is_none());
        assert_eq!(g.budget(t + secs(35), 72, Some(43)).unwrap().count, 1);
        assert!(g.budget(t + secs(60), 99, Some(43)).is_none());
        assert!(g.budget(t + secs(85), 90, None).is_none());
        assert_eq!(g.budget(t + secs(95), 90, None).unwrap().count, 3);
    }
    #[test]
    fn small_active_recent_and_cooling_processes_are_not_ranked() {
        let now = Instant::now();
        let mut g = Gate::default();
        assert!(g.budget(now, 82, None).is_none());
        let plan = g.budget(now + secs(10), 82, None).unwrap();
        assert_eq!(plan.count, 2);
        let mut items = vec![
            idle(1, 200),
            idle(2, 240),
            idle(3, 127),
            idle(4, 130),
            idle(5, 180),
        ];
        items[0].active = true;
        items[1].quiet = 44.;
        let mut b = Book::default();
        b.record(&report(&items[4..]), true, "测试", now);
        let scores = plan.scores(items, &b, now + secs(10));
        assert_eq!(scores.len(), 1);
        assert!(scores.contains_key(&idle(4, 130).t));
    }
    #[test]
    fn many_faults_extend_cooldown_and_whole_invalidates_pending() {
        let mut b = Book::default();
        let now = Instant::now();
        let mut probes = [idle(5, 42)];
        b.record(&report(&probes), false, "", now);
        for s in (5..=120).step_by(5) {
            probes[0].faults += 2000;
            b.sample(&probes, now + secs(s));
        }
        let f = &b.feedback[&probes[0].t];
        assert_eq!(f.rank(200 * MIB, now + secs(200)), 0);
        assert!(f.rank(200 * MIB, now + secs(421)) > 0);
        b.record(&report(&probes), false, "", now + secs(430));
        b.record(
            &Report {
                whole: true,
                ..Report::default()
            },
            false,
            "",
            now + secs(435),
        );
        assert!(b.feedback.values().all(|f| f.trial.is_none()));
    }
}
