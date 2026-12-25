//! What the PC was doing: the lines of the graphs, the last hour moment by moment, and who used how much each day.
//! It stays on this PC, in Pulse's own folder.
use crate::probe::{Kind, Snap};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub const POINTS: usize = 120;
const HOUR: i64 = 3600;
const DAYS: usize = 30;

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
/// Year, month, day, hour, minute, on this PC's clock.
pub fn clock(t: i64) -> [u16; 5] {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let v = (t + 11_644_473_600) * 10_000_000;
    let f = FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 };
    let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        let _ = FileTimeToSystemTime(&f, &mut u);
        let _ = SystemTimeToTzSpecificLocalTime(None, &u, &mut l);
    }
    [l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute]
}
pub fn day(t: i64) -> String {
    let c = clock(t);
    format!("{:04}-{:02}-{:02}", c[0], c[1], c[2])
}
pub fn hour(t: i64) -> String {
    let c = clock(t);
    format!("{:02}:{:02}", c[3], c[4])
}

/// One reading, kept for an hour, with who was behind it.
#[derive(Clone, Debug)]
pub struct Moment {
    pub t: i64,
    pub cpu: f32,
    pub mem: f32,
    pub disk: f32,
    pub gpu: f32,
    pub top_cpu: Vec<(Arc<str>, f32)>,
    pub top_mem: Vec<(Arc<str>, u64)>,
    pub top_disk: Vec<(Arc<str>, f64)>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Use {
    pub name: String,
    pub path: String,
    /// seconds of one whole processor core
    pub cpu: f64,
    pub net: f64,
    pub disk: f64,
    pub open: f64,
    /// seconds in front of you
    pub front: f64,
}
#[derive(Default)]
pub struct Trail {
    pub hour: VecDeque<Moment>,
    pub lines: HashMap<String, VecDeque<f32>>,
    pub days: BTreeMap<String, HashMap<String, Use>>,
    last: Option<i64>,
    changed: bool,
}

fn file() -> std::path::PathBuf {
    crate::system::data_dir().join("history.json")
}
impl Trail {
    pub fn load() -> Trail {
        Trail { days: std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(), ..Default::default() }
    }
    pub fn save(&mut self) {
        if !std::mem::take(&mut self.changed) {
            return;
        }
        while self.days.len() > DAYS {
            self.days.pop_first();
        }
        let tmp = file().with_extension("new");
        if let Ok(b) = serde_json::to_vec(&self.days)
            && std::fs::write(&tmp, b).is_ok()
        {
            let _ = std::fs::rename(tmp, file());
        }
    }
    pub fn line(&self, k: &str) -> Vec<f32> {
        self.lines.get(k).map(|v| v.iter().copied().collect()).unwrap_or_default()
    }
    pub fn add(&mut self, s: &Snap) {
        let t = now();
        self.add_at(s, t, front());
    }
    pub fn add_at(&mut self, s: &Snap, t: i64, front: Option<u32>) {
        // the first reading knows no speeds yet
        if s.n < 2 {
            return;
        }
        let mut put = |k: String, v: f32| {
            let l = self.lines.entry(k).or_default();
            l.push_back(v);
            if l.len() > POINTS {
                l.pop_front();
            }
        };
        put("cpu".into(), s.cpu);
        put("mem".into(), s.mem_part());
        put("disk".into(), s.disk_busy());
        put("gpu".into(), s.gpu_busy());
        put("net".into(), s.net_rate() as f32);
        for (i, c) in s.cores.iter().enumerate() {
            put(format!("core{i}"), *c);
        }
        for d in &s.disks {
            put(format!("disk:{}", d.name), d.busy);
            put(format!("diskr:{}", d.name), d.read as f32);
            put(format!("diskw:{}", d.name), d.write as f32);
        }
        for n in &s.nets {
            put(format!("netd:{}", n.name), n.down as f32);
            put(format!("netu:{}", n.name), n.up as f32);
        }
        for (i, g) in s.gpus.iter().enumerate() {
            put(format!("gpu{i}"), g.busy);
            put(format!("vram{i}"), if g.vram_total > 0 { g.vram as f32 / g.vram_total as f32 * 100.0 } else { 0.0 });
        }
        for g in &s.groups {
            put(format!("app:{}", g.key), g.cpu);
            put(format!("appm:{}", g.key), g.mem as f32);
        }
        // programs that are gone take their lines with them
        if s.n % 60 == 0 {
            self.lines.retain(|k, _| k.strip_prefix("app:").or(k.strip_prefix("appm:")).is_none_or(|k| s.group(k).is_some()));
        }

        let three = |mut v: Vec<(Arc<str>, f64)>| {
            v.sort_by(|a, b| b.1.total_cmp(&a.1));
            v.truncate(3);
            v
        };
        let of = |f: &dyn Fn(&crate::probe::Group) -> f64| three(s.groups.iter().map(|g| (g.name.clone(), f(g))).filter(|v| v.1 > 0.0).collect());
        self.hour.push_back(Moment {
            t,
            cpu: s.cpu,
            mem: s.mem_part(),
            disk: s.disk_busy(),
            gpu: s.gpu_busy(),
            top_cpu: of(&|g| g.cpu as f64).into_iter().map(|v| (v.0, v.1 as f32)).collect(),
            top_mem: of(&|g| g.mem as f64).into_iter().map(|v| (v.0, v.1 as u64)).collect(),
            top_disk: of(&|g| g.disk),
        });
        while self.hour.front().is_some_and(|m| m.t < t - HOUR) {
            self.hour.pop_front();
        }

        // a gap means the PC slept, or Pulse was paused: nobody used anything then
        let dt = self.last.map_or(0, |l| t - l).clamp(0, 10) as f64;
        self.last = Some(t);
        if dt == 0.0 {
            return;
        }
        self.changed = true;
        let d = self.days.entry(day(t)).or_default();
        for g in &s.groups {
            let ahead = front.is_some_and(|f| g.procs.iter().any(|i| s.procs[*i].pid == f));
            if g.kind != Kind::App && g.cpu < 0.05 && g.net < 1.0 && g.disk < 1.0 && !d.contains_key(&*g.key) {
                continue;
            }
            let u = d.entry(g.key.to_string()).or_default();
            if u.name.is_empty() {
                (u.name, u.path) = (g.name.to_string(), g.path.to_string());
            }
            u.cpu += g.cpu as f64 / 100.0 * s.cores.len() as f64 * dt;
            u.net += g.net * dt;
            u.disk += g.disk * dt;
            u.open += dt;
            u.front += if ahead { dt } else { 0.0 };
        }
    }
    /// Added up over the last `n` days, today included.
    pub fn total(&self, n: usize) -> Vec<(String, Use)> {
        let from = day(now() - (n as i64 - 1) * 86400);
        // in a fixed order: equal rows must not trade places from one picture to the next
        let mut m: BTreeMap<&String, Use> = BTreeMap::new();
        for (_, d) in self.days.range(from..) {
            for (k, u) in d {
                let e = m.entry(k).or_default();
                (e.name, e.path) = (u.name.clone(), u.path.clone());
                e.cpu += u.cpu;
                e.net += u.net;
                e.disk += u.disk;
                e.open += u.open;
                e.front += u.front;
            }
        }
        m.into_iter().map(|(k, u)| (k.clone(), u)).collect()
    }
}
/// The program in front, unless nobody has touched the PC for five minutes.
fn front() -> Option<u32> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let mut l = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut l).as_bool() && windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(l.dwTime) > 300_000 {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

/// The worst stretch of the last hour: when, and who was behind it. Nothing if it was a calm hour.
pub fn worst(h: &VecDeque<Moment>) -> Option<&Moment> {
    // a single busy second is nothing to worry about: look for ten in a row
    let v: Vec<&Moment> = h.iter().collect();
    let load = |m: &Moment| m.cpu.max(m.disk).max(if m.mem > 92.0 { m.mem } else { 0.0 });
    let mut best: Option<(f32, usize)> = None;
    for w in v.windows(5).enumerate() {
        let k = w.1.iter().map(|m| load(m)).fold(f32::MAX, f32::min);
        if k > 80.0 && best.is_none_or(|b| k > b.0) {
            best = Some((k, w.0 + 2));
        }
    }
    best.map(|b| v[b.1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::know::Safe;
    use crate::probe::Group;
    fn snap(n: u64, cpu: f32) -> Snap {
        let g = Group { key: "a".into(), name: "A".into(), path: "".into(), kind: Kind::App, procs: vec![], cpu, mem: 5, disk: 10.0, net: 0.0, gpu: 0.0, hung: false, paused: false, eco: false, safe: Safe::Work, what: "".into() };
        Snap { n, cpu, cores: vec![0.0; 4], groups: vec![g], ..Default::default() }
    }
    #[test]
    fn a_day_adds_up_and_sleep_does_not_count() {
        let mut t = Trail::default();
        let t0 = now();
        for i in 0..11 {
            t.add_at(&snap(i + 2, 50.0), t0 + i as i64, None);
        }
        // the PC slept for an hour: at most ten seconds of it count
        t.add_at(&snap(20, 50.0), t0 + 3600, None);
        let u = t.total(2).pop().unwrap().1;
        assert_eq!(u.open, 20.0);
        assert!((u.cpu - 40.0).abs() < 0.01, "{}", u.cpu);
    }
    #[test]
    fn equal_rows_stay_in_order() {
        let mut t = Trail::default();
        let d = t.days.entry(day(now())).or_default();
        for i in 0..200 {
            d.insert(format!("app{i}"), Use { name: format!("App {}", i % 20), open: 60.0, ..Default::default() });
        }
        let names = |t: &Trail| t.total(1).into_iter().map(|u| u.0).collect::<Vec<_>>();
        let first = names(&t);
        for _ in 0..20 {
            // reading it from disk again must not matter either
            t.days = serde_json::from_slice(&serde_json::to_vec(&t.days).unwrap()).unwrap();
            assert_eq!(names(&t), first);
        }
    }
    #[test]
    fn finds_the_slow_moment() {
        let mut t = Trail::default();
        for i in 0..60 {
            t.add_at(&snap(i + 2, if (30..40).contains(&i) { 95.0 } else if i == 5 { 100.0 } else { 10.0 }), 1000 + i as i64, None);
        }
        let w = worst(&t.hour).unwrap();
        assert!((1030..1040).contains(&w.t), "{}", w.t);
        assert_eq!(&*w.top_cpu[0].0, "A");
        assert_eq!(t.lines["cpu"].len(), 60);
    }
}
