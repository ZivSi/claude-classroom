//! Simulates sessions, reporter, watcher, network and app at random, and compares what is shown with the truth.
//! The seats at the tables are tested with the scene.
use crate::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use SessionStatus::*;

pub struct Random(pub u64);

impl Random {
    /// From 0 up to, but not including, the number.
    pub fn next(&mut self, below: i64) -> i64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % below as u64) as i64
    }

    fn coin(&mut self) -> bool {
        self.next(2) == 0
    }
}

struct Sim {
    id: String,
    open: bool,
    asleep: bool,
    account: i64,
    last_event: Time,
    ended: Time,
    /// The watcher's memory.
    last: Option<SessionReport>,
    waits: Option<(&'static str, String)>,
    truth: SessionStatus,
    awake_since: Time,
    removed_by_person: bool,
    n: i32,
    forgot: bool,
}

struct World {
    rough: bool,
    random: Random,
    clock: Arc<FakeClock>,
    store: SessionStore,
    clock_off: i64,
    sims: Vec<Sim>,
    net: Vec<(Time, SessionReport)>,
    hub_up_since: Time,
    next_beat: Time,
    stay: Option<i64>,
    /// Whom the person has sent to the sofa, and who has finished and waits for that.
    dismissed: HashSet<String>,
    waiting: HashSet<String>,
    history: Vec<String>,
    seed: u64,
    problems: BTreeMap<String, (i32, String)>,
}

fn report(status: Option<SessionStatus>, call: &str, agent: &str, action_done: bool, rank: i32) -> SessionReport {
    SessionReport { status, call: some(call), agent: some(agent), action_done, rank, action: some(call), ..Default::default() }
}

impl World {
    fn now(&self) -> Time {
        self.clock.now()
    }

    fn bad(&mut self, what: String) {
        let story = format!("seed {} {}: {}", self.seed, time::format(self.now()), self.history.join(" | "));
        self.problems.entry(what).or_insert((0, story)).0 += 1;
    }

    fn note(&mut self, what: String) {
        self.history.push(format!("{} {what}", &time::format(self.now())[11..]));
        if self.history.len() > 14 {
            self.history.remove(0);
        }
    }

    fn tick(&mut self, ms: i64) {
        self.clock.add(ms);
        let now = self.now();
        let (mut arrived, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.net).into_iter().partition(|m| m.0 <= now);
        self.net = later;
        arrived.sort_by_key(|m| m.0);
        for (_, r) in arrived {
            if self.store.is_clock_acceptable(&r) {
                self.store.apply(&r);
            }
        }
    }

    fn send(&mut self, i: usize, r: SessionReport) {
        self.tick(100);
        let now = self.now();
        let s = &mut self.sims[i];
        let r = SessionReport { sent_at: now + self.clock_off, machine: "PC".into(), session_id: s.id.clone(), account_id: Some(format!("acc{}", s.account)), ..r };
        s.last_event = now;
        s.removed_by_person = false;
        s.n += 1;
        if !r.ended {
            let known = s.last.as_ref().and_then(|l| l.questions.as_deref()).unwrap_or(&[]);
            let (status, open) = Question::after(s.last.as_ref().and_then(|l| l.status), known, &r, r.sent_at);
            s.last = Some(SessionReport { status, questions: Some(open), action: some(""), agent: None, call: None, ..r.clone() });
        }
        let what = format!("{} {:?} {:?}/{:?} end={} done={}", s.id, r.status, r.agent, r.call, r.ended, r.action_done);
        let delay = 5 + self.random.next(if self.rough { 1495 } else { 55 });
        self.net.push((now + delay, r.clone()));
        if self.rough && self.random.next(6) == 0 {
            self.net.push((now + delay + self.random.next(5) * SECOND, r));
        }
        self.note(what);
    }

    fn step(&mut self) {
        if self.sims.len() < 3 || (self.sims.len() < 25 && self.random.next(12) == 0) {
            let now = self.now();
            self.sims.push(Sim {
                id: format!("n{}", self.sims.len()),
                open: true,
                asleep: false,
                account: self.random.next(3),
                last_event: now,
                ended: now,
                last: None,
                waits: None,
                truth: Idle,
                awake_since: now,
                removed_by_person: false,
                n: 0,
                forgot: false,
            });
            self.send(self.sims.len() - 1, SessionReport { status: Some(Idle), ..Default::default() });
        }
        let i = self.random.next(self.sims.len() as i64) as usize;
        let s = &self.sims[i];
        let (awake, free, n, waits) = (s.open && !s.asleep, s.open && !s.asleep && s.waits.is_none(), s.n, s.waits.clone().filter(|_| s.open && !s.asleep));
        let (open, ended) = (s.open, s.ended);
        match self.random.next(19) {
            0 if awake => {
                self.sims[i].waits = None;
                self.sims[i].truth = Working;
                self.send(i, report(Some(Working), "", "", false, 0));
            }
            1 | 2 if free => {
                self.sims[i].truth = Working;
                let agent = if self.random.coin() { "" } else { "sub" };
                self.send(i, report(Some(Working), &format!("t{n}"), agent, false, 0));
            }
            3 | 4 if free => {
                let (agent, call) = (if self.random.coin() { "" } else { "sub" }, format!("q{n}"));
                self.sims[i].truth = Working;
                self.send(i, report(Some(Working), &call, agent, false, 0));
                self.tick(100);
                let s = &mut self.sims[i];
                s.waits = Some((agent, call.clone()));
                s.forgot = false;
                s.truth = NeedsYou;
                self.send(i, report(Some(NeedsYou), &call, agent, false, 1));
            }
            5 | 6 => {
                // Somebody else works.
                if let Some((agent, _)) = waits {
                    let done = self.random.coin();
                    self.send(i, report(Some(Working), &format!("o{n}"), if agent.is_empty() { "sub" } else { "" }, done, 0));
                }
            }
            7 => {
                if let Some((agent, call)) = waits {
                    self.sims[i].waits = None;
                    self.sims[i].truth = Working;
                    self.send(i, report(Some(Working), &call, agent, true, 0));
                }
            }
            8 if free => {
                self.sims[i].truth = Finished;
                self.send(i, report(Some(Finished), "", "", false, 2));
            }
            9 if awake => {
                self.sims[i].waits = None;
                self.sims[i].truth = Idle;
                self.send(i, report(Some(Idle), "", "", false, 2));
            }
            10 if awake && self.random.coin() => {
                let now = self.now();
                let s = &mut self.sims[i];
                s.open = false;
                s.ended = now;
                s.waits = None;
                self.send(i, SessionReport { ended: true, rank: 3, ..Default::default() });
            }
            11 if !open && self.now() - ended > 8 * SECOND => {
                let now = self.now();
                let s = &mut self.sims[i];
                s.open = true;
                s.asleep = false;
                s.awake_since = now;
                s.truth = Idle;
                self.send(i, report(Some(Idle), "", "", false, 0));
            }
            12 => {
                let now = self.now();
                let s = &mut self.sims[i];
                s.asleep = s.open && !s.asleep;
                if !s.asleep {
                    s.awake_since = now;
                }
                let what = format!("{} asleep={}", s.id, s.asleep);
                self.note(what);
            }
            13 => {
                let visible = self.store.snapshot();
                if !visible.is_empty() && self.random.next(3) == 0 {
                    let key = visible[self.random.next(visible.len() as i64) as usize].key().to_string();
                    self.tick(6 * SECOND);
                    self.store.remove(&key);
                    self.waiting.remove(&key);
                    let s = self.sims.iter_mut().find(|s| s.id == key).unwrap();
                    s.removed_by_person = true;
                    s.forgot = true;
                    self.note(format!("x {key}"));
                }
            }
            14 => {
                self.tick(6 * SECOND);
                if self.random.next(3) == 0 {
                    self.restart();
                }
            }
            15 if self.random.next(4) == 0 => {
                self.tick(6 * SECOND);
                self.clock.add((2 + self.random.next(38)) * MINUTE);
                self.sims.iter_mut().for_each(|s| s.forgot = true);
                self.net.clear();
                self.hub_up_since = self.now();
                self.note("hub slept".into());
                self.store.snapshot();
            }
            // Once: a second correction that undoes the first can hide a report.
            16 if self.rough && self.clock_off == 0 && self.random.next(4) == 0 => {
                self.tick(6 * SECOND);
                self.clock_off = (self.random.next(7) - 3) * 150 * SECOND;
                self.note(format!("clock off {}", self.clock_off));
                self.sims.iter_mut().for_each(|s| s.last = None);
            }
            17 => {
                self.stay = [None, Some(MINUTE), Some(10 * MINUTE)][self.random.next(3) as usize];
                self.store.set_ghosts_stay_for(self.stay);
            }
            18 => {
                let waiting: Vec<_> = self.store.look().tables.into_iter().filter(|s| s.waits_to_be_seen()).collect();
                if !waiting.is_empty() {
                    let key = waiting[self.random.next(waiting.len() as i64) as usize].key().to_string();
                    self.store.dismiss(&key);
                    self.note(format!("to the sofa {key}"));
                    self.dismissed.insert(key);
                }
            }
            _ => {}
        }
        let length = if self.random.next(4) == 0 { 1 + self.random.next(699) } else { 1 + self.random.next(7) };
        for t in (0..length).step_by(5) {
            self.tick(5.min(length - t) * SECOND);
            let now = self.now();
            if now >= self.next_beat {
                self.next_beat = now + 20 * SECOND;
                for s in self.sims.iter().filter(|s| s.open && !s.asleep) {
                    if let Some(l) = &s.last {
                        self.store.apply(&SessionReport {
                            beat: true,
                            happened_at: Some(l.sent_at),
                            sent_at: now + self.clock_off,
                            action_done: false,
                            ..l.clone()
                        });
                    }
                }
            }
            self.check();
        }
    }

    fn restart(&mut self) {
        let now = self.now();
        let shown = |store: &SessionStore| -> Vec<(String, SessionStatus)> { store.snapshot().iter().map(|s| (s.key().into(), s.status_at(now))).collect() };
        let ghosts: HashSet<String> = self.store.snapshot().iter().filter(|s| s.ended_at.is_some()).map(|s| s.key().into()).collect();
        let before: Vec<_> = shown(&self.store).into_iter().filter(|s| s.1 != Gone && !ghosts.contains(&s.0)).collect();
        let saved = self.store.save();
        self.store = SessionStore::new(self.clock.clone());
        self.store.set_ghosts_stay_for(self.stay);
        self.store.load(&saved);
        self.hub_up_since = now;
        self.note("restart".into());
        let after = shown(&self.store);
        if before != after.iter().filter(|a| before.iter().any(|b| b.0 == a.0)).cloned().collect::<Vec<_>>() {
            self.bad("restart shows something else".into());
        }
        for s in &mut self.sims {
            s.forgot |= !after.iter().any(|a| a.0 == s.id);
        }
    }

    fn check(&mut self) {
        let (now, patience) = (self.now(), if self.rough { 27 } else { 7 } * SECOND);
        let snapshot = self.store.snapshot();
        let mut bad = Vec::new();
        let sims: HashMap<&str, &Sim> = self.sims.iter().map(|s| (s.id.as_str(), s)).collect();
        let hub_is_up = now - self.hub_up_since > 30 * SECOND;
        for x in &snapshot {
            let (q, status) = (sims[x.key()], x.status_at(now));
            let calm = now - q.last_event > patience;
            if q.removed_by_person && calm {
                bad.push("removed one returned".into());
            }
            if !q.open && calm && !matches!(status, Gone | Finished) && now - q.ended > 7 * SECOND {
                bad.push("ended one is alive".into());
            }
            if q.open && !q.asleep && calm && now - q.awake_since > 30 * SECOND && hub_is_up && q.last.is_some() {
                let aged = matches!((status, q.truth), (Quiet, Working) | (Idle, Finished)) || (status == Working && q.truth == Finished && x.crew(now).next().is_some());
                if status == Gone {
                    bad.push("live one is a ghost".into());
                } else if q.waits.is_some() && status != NeedsYou && !q.forgot {
                    bad.push("question hidden".into());
                } else if q.waits.is_none() && status != q.truth && !aged {
                    bad.push(format!("wrong status {:?} shown as {status:?}", q.truth));
                }
            }
            if x.gone_since(now).zip(self.stay).is_some_and(|(gone, stay)| now - gone > stay + SECOND) && status != Finished {
                bad.push("ghost stays too long".into());
            }
        }
        let shown: HashSet<&str> = snapshot.iter().map(|s| s.key()).collect();
        if shown.len() != snapshot.len() {
            bad.push("double session".into());
        }
        for q in &self.sims {
            let there = q.open && !q.asleep && !q.removed_by_person && q.last.is_some();
            if there && now - q.last_event > patience && now - q.awake_since > 30 * SECOND && hub_is_up && !shown.contains(q.id.as_str()) {
                bad.push("live one is missing".into());
            }
        }
        // Whoever has finished waits at the table for the person, whatever happens to its computer or the app.
        let look = self.store.look();
        let at_table: HashSet<&str> = look.tables.iter().map(|s| s.key()).collect();
        if look.sofa.iter().any(|s| !self.dismissed.contains(s.key())) {
            bad.push("on the sofa without being sent there".into());
        }
        if self.waiting.iter().any(|key| !at_table.contains(key.as_str()) && !self.dismissed.contains(key)) {
            bad.push("finished one left before it was seen".into());
        }
        self.waiting = look.tables.iter().filter(|s| s.waits_to_be_seen()).map(|s| s.key().into()).collect();
        self.dismissed.retain(|key| !self.waiting.contains(key));
        bad.into_iter().for_each(|what| self.bad(what));
    }
}

fn random_life(rough: bool) {
    let mut problems = BTreeMap::new();
    for seed in 0..60 {
        let clock = Arc::new(FakeClock::new(NOON));
        let mut world = World {
            rough,
            random: Random(seed),
            store: SessionStore::new(clock.clone()),
            clock,
            clock_off: 0,
            sims: Vec::new(),
            net: Vec::new(),
            hub_up_since: NOON,
            next_beat: NOON,
            stay: Some(10 * MINUTE),
            dismissed: HashSet::new(),
            waiting: HashSet::new(),
            history: Vec::new(),
            seed,
            problems,
        };
        for _ in 0..400 {
            world.step();
        }
        problems = world.problems;
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn random_life_smooth() {
    random_life(false);
}

#[test]
fn random_life_rough() {
    random_life(true);
}

#[test]
fn nothing_grows_without_limit() {
    let t = test();
    let mut n = 0;
    for _ in 0..12 * 24 * 10 {
        t.clock.add(5 * MINUTE);
        for i in 0..5 {
            n += 1;
            let r = SessionReport { session_id: format!("k{n}"), ..t.report(Some(Working), 0) };
            t.store.apply(&r);
            t.store.apply(&SessionReport { beat: true, ..r.clone() });
            if i < 3 {
                t.store.apply(&SessionReport { ended: true, sent_at: t.now() + SECOND, ..r });
            }
        }
        t.store.snapshot();
    }
    let (sessions, ended, lost, completed) = t.store.sizes();
    assert!(sessions <= 500 && ended < 3000 && lost < 1500 && completed <= 100, "{sessions} {ended} {lost} {completed}");
}
