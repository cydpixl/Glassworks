//! Keeps watch while nobody is looking: watched programs, rules, things that hang. Runs with every reading.
use crate::act;
use crate::know;
use crate::probe::{Group, Snap};
use crate::system::{Pin, Rule};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Guard {
    pub pins: Vec<Pin>,
    pub rules: BTreeMap<String, Rule>,
    pub hung: bool,
    /// tests: say what would be done, do nothing
    pub dry: bool,
    /// ended here on purpose: neither news nor a reason to start it again
    pub meant: HashMap<String, Instant>,
    pub seen: Seen,
}
#[derive(Default)]
pub struct Seen {
    /// readings in a row above the limit, by pin and kind
    over: HashMap<(String, u8), (u32, Option<Instant>)>,
    was: HashSet<String>,
    ruled: HashSet<(u32, i64)>,
    stuck: HashMap<String, (u32, bool)>,
    started: HashMap<String, (Instant, u32)>,
}
#[derive(Debug, PartialEq, Clone)]
pub enum Word {
    Say(String, String),
    Start(String),
    Apply(String, Rule),
}
impl Guard {
    pub fn look(&mut self, s: &Snap) -> Vec<Word> {
        let mut out = vec![];
        self.meant.retain(|_, t| t.elapsed() < Duration::from_secs(20));
        for p in &self.pins {
            let g = s.group(&p.key);
            if let Some(g) = g {
                self.seen.was.insert(p.key.clone());
                let mut check = |kind: u8, bad: bool, text: String| {
                    let e = self.seen.over.entry((p.key.clone(), kind)).or_default();
                    e.0 = if bad { e.0 + 1 } else { 0 };
                    // a moment is nothing; and once said, it stays said for ten minutes
                    if e.0 == 8 && e.1.is_none_or(|t| t.elapsed() > Duration::from_secs(600)) {
                        e.1 = Some(Instant::now());
                        out.push(Word::Say(p.name.clone(), text));
                    }
                };
                check(0, p.cpu > 0.0 && g.cpu > p.cpu, format!("Using {} of the processor", know::percent(g.cpu)));
                check(1, p.mem > 0.0 && g.mem as f32 > p.mem * 1_048_576.0, format!("Using {} of memory", know::bytes(g.mem)));
            } else if self.seen.was.remove(&p.key) && !self.meant.contains_key(&p.key) {
                if p.keep && !p.path.is_empty() {
                    // one that stops again and again is broken; starting it for ever helps nobody
                    let e = self.seen.started.entry(p.key.clone()).or_insert((Instant::now(), 0));
                    if e.0.elapsed() > Duration::from_secs(300) {
                        *e = (Instant::now(), 0);
                    }
                    e.1 += 1;
                    if e.1 <= 3 {
                        out.push(Word::Start(p.path.clone()));
                        out.push(Word::Say(p.name.clone(), "It stopped and was started again".into()));
                    } else if e.1 == 4 {
                        out.push(Word::Say(p.name.clone(), "It keeps stopping".into()));
                    }
                } else if p.closes {
                    out.push(Word::Say(p.name.clone(), "It has closed".into()));
                }
            }
        }
        if self.hung {
            let now: HashMap<&str, &Group> = s.groups.iter().filter(|g| g.hung).map(|g| (&*g.key, g)).collect();
            self.seen.stuck.retain(|k, _| now.contains_key(k.as_str()));
            for (k, g) in now {
                let e = self.seen.stuck.entry(k.into()).or_default();
                e.0 += 1;
                if e.0 >= 10 && !e.1 {
                    e.1 = true;
                    out.push(Word::Say(g.name.to_string(), "It is not answering".into()));
                }
            }
        }
        if !self.rules.is_empty() {
            for g in &s.groups {
                let Some(r) = self.rules.get(&*g.key) else { continue };
                let new: Vec<_> = g.procs.iter().map(|i| s.procs[*i].key()).filter(|k| !self.seen.ruled.contains(k)).collect();
                if !new.is_empty() {
                    self.seen.ruled.extend(new);
                    out.push(Word::Apply(g.key.to_string(), r.clone()));
                }
            }
        }
        self.seen.ruled.retain(|k| s.find(*k).is_some());
        out
    }
    pub fn forget(&mut self, key: &str, s: &Snap) {
        if let Some(g) = s.group(key) {
            g.procs.iter().for_each(|i| _ = self.seen.ruled.remove(&s.procs[*i].key()));
        }
    }
    pub fn carry_out(words: Vec<Word>, s: &Snap) {
        for w in words {
            match w {
                Word::Say(a, b) => crate::system::notify(&a, &b),
                Word::Start(p) => _ = act::run(&format!("\"{p}\""), false),
                Word::Apply(k, r) => {
                    for p in s.group(&k).into_iter().flat_map(|g| &g.procs).map(|i| &s.procs[*i]) {
                        let _ = if r.eco { act::eco(p, true) } else { act::priority(p, r.priority) };
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::blank;
    fn snap(cpu: f32, there: bool) -> Snap {
        let mut s = Snap { procs: if there { vec![blank(7, "a.exe", "C:\\X\\Y\\a.exe")] } else { vec![] }, ..Default::default() };
        s.procs.iter_mut().for_each(|p| p.cpu = cpu);
        crate::probe::group(&mut s);
        s
    }
    fn pin() -> Pin {
        Pin { key: "c:\\x\\y\\a.exe".into(), name: "A".into(), path: "C:\\X\\Y\\a.exe".into(), cpu: 50.0, closes: true, ..Default::default() }
    }
    #[test]
    fn says_it_once_and_only_when_it_lasts() {
        let mut g = Guard { pins: vec![pin()], ..Default::default() };
        let said = |g: &mut Guard, cpu, n| (0..n).map(|_| g.look(&snap(cpu, true)).len()).sum::<usize>();
        assert_eq!(said(&mut g, 90.0, 5), 0);
        assert_eq!(said(&mut g, 10.0, 1), 0);
        assert_eq!(said(&mut g, 90.0, 30), 1);
        assert_eq!(g.look(&snap(0.0, false)), vec![Word::Say("A".into(), "It has closed".into())]);
        assert!(g.look(&snap(0.0, false)).is_empty());
    }
    #[test]
    fn starts_again_but_not_for_ever_and_not_against_your_will() {
        let mut g = Guard { pins: vec![Pin { keep: true, ..pin() }], ..Default::default() };
        let mut starts = 0;
        for _ in 0..8 {
            g.look(&snap(0.0, true));
            starts += g.look(&snap(0.0, false)).iter().filter(|w| matches!(w, Word::Start(_))).count();
        }
        assert_eq!(starts, 3);
        g.look(&snap(0.0, true));
        g.meant.insert(pin().key, Instant::now());
        assert!(g.look(&snap(0.0, false)).is_empty());
    }
    #[test]
    fn a_rule_is_applied_once_to_each_process() {
        let mut g = Guard { rules: [(pin().key, Rule { name: "A".into(), priority: 0x4000, eco: false })].into(), ..Default::default() };
        assert_eq!(g.look(&snap(0.0, true)).len(), 1);
        assert_eq!(g.look(&snap(0.0, true)).len(), 0);
        g.look(&snap(0.0, false));
        assert_eq!(g.look(&snap(0.0, true)).len(), 1);
    }
}
