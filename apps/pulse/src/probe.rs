//! Reads the PC, once a second or so, on a thread of its own. Everything comes from the kernel's own table of processes in
//! one call, so it costs next to nothing and works without administrator rights.
use crate::know::{self, Safe};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PWSTR, w};

windows_core::link!("ntdll.dll" "system" fn NtQuerySystemInformation(class: u32, buf: *mut c_void, len: u32, need: *mut u32) -> i32);
windows_core::link!("ntdll.dll" "system" fn NtQueryInformationProcess(h: HANDLE, class: u32, buf: *mut c_void, len: u32, need: *mut u32) -> i32);

#[derive(Default, Clone, Debug)]
pub struct Info {
    pub desc: String,
    pub company: String,
    pub version: String,
}
#[derive(Default, Clone, Debug)]
pub struct Own {
    pub cmd: String,
    pub user: String,
    pub admin: bool,
    pub bits32: bool,
}
#[derive(Clone, Debug)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    pub born: i64,
    pub name: Arc<str>,
    pub path: Arc<str>,
    pub info: Arc<Info>,
    pub own: Arc<Own>,
    /// share of the whole processor, 0 to 100
    pub cpu: f32,
    pub cpu_time: i64,
    pub mem: u64,
    pub working: u64,
    pub commit: u64,
    pub read: f64,
    pub write: f64,
    pub net: f64,
    pub gpu: f32,
    pub vram: u64,
    pub threads: u32,
    pub handles: u32,
    pub priority: i32,
    pub session: u32,
    pub paused: bool,
    pub hung: bool,
    pub eco: bool,
    pub windows: Vec<(isize, Arc<str>)>,
    pub services: Vec<Arc<str>>,
}
impl Proc {
    pub fn disk(&self) -> f64 {
        self.read + self.write
    }
    pub fn key(&self) -> (u32, i64) {
        (self.pid, self.born)
    }
    pub fn title(&self) -> &str {
        if let Some((n, _, _)) = know::known(&self.name)
            && !n.is_empty()
            && (self.path.is_empty() || know::in_windows(&self.path) || self.info.desc.is_empty())
        {
            return n;
        }
        if self.info.desc.trim().is_empty() { self.name.trim_end_matches(".exe") } else { &self.info.desc }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
pub enum Kind {
    App,
    Back,
    Windows,
}
#[derive(Clone, Debug)]
pub struct Group {
    /// the same from one second to the next, and from one day to the next
    pub key: Arc<str>,
    pub name: Arc<str>,
    pub path: Arc<str>,
    pub kind: Kind,
    /// places in `Snap::procs`; the first is the one the others came from
    pub procs: Vec<usize>,
    pub cpu: f32,
    pub mem: u64,
    pub disk: f64,
    pub net: f64,
    pub gpu: f32,
    pub hung: bool,
    pub paused: bool,
    pub eco: bool,
    pub safe: Safe,
    pub what: Arc<str>,
}
#[derive(Clone, Debug, Default)]
pub struct Disk {
    pub name: String,
    /// "SSD", "Hard disk" or nothing
    pub model: String,
    pub busy: f32,
    pub read: f64,
    pub write: f64,
    pub wait_ms: f64,
    pub total: u64,
    pub free: u64,
}
#[derive(Clone, Debug, Default)]
pub struct Net {
    pub name: String,
    pub card: String,
    pub wifi: bool,
    pub down: f64,
    pub up: f64,
    pub speed: u64,
    pub got: u64,
    pub sent: u64,
}
#[derive(Clone, Debug, Default)]
pub struct Gpu {
    pub name: String,
    pub busy: f32,
    pub engines: Vec<(String, f32)>,
    pub vram: u64,
    pub vram_total: u64,
    pub shared: u64,
    pub temp: u32,
    pub watts: f32,
    pub fan: u32,
    pub clock: u32,
    pub driver: String,
}
#[derive(Clone, Debug, Default)]
pub struct Mem {
    pub total: u64,
    pub free: u64,
    pub cached: u64,
    pub commit: u64,
    pub commit_limit: u64,
    pub paged: u64,
    pub nonpaged: u64,
    pub squeezed: u64,
}
#[derive(Clone, Debug, Default)]
pub struct Snap {
    pub n: u64,
    pub procs: Vec<Proc>,
    pub groups: Vec<Group>,
    pub cpu: f32,
    pub kernel: f32,
    pub cores: Vec<f32>,
    pub mhz: f32,
    pub mem: Mem,
    pub disks: Vec<Disk>,
    pub nets: Vec<Net>,
    pub gpus: Vec<Gpu>,
    pub threads: u32,
    pub handles: u32,
    pub up: u64,
    /// milliseconds this reading took
    pub cost: f32,
    /// network use is known for each program
    pub net_each: bool,
}
impl Snap {
    pub fn mem_part(&self) -> f32 {
        (self.mem.total.saturating_sub(self.mem.free)) as f32 / self.mem.total.max(1) as f32 * 100.0
    }
    pub fn disk_busy(&self) -> f32 {
        self.disks.iter().map(|d| d.busy).fold(0.0, f32::max)
    }
    pub fn net_rate(&self) -> f64 {
        self.nets.iter().map(|n| n.down + n.up).sum()
    }
    pub fn gpu_busy(&self) -> f32 {
        self.gpus.iter().map(|g| g.busy).fold(0.0, f32::max)
    }
    pub fn find(&self, key: (u32, i64)) -> Option<&Proc> {
        self.procs.iter().find(|p| p.key() == key)
    }
    pub fn group(&self, key: &str) -> Option<&Group> {
        self.groups.iter().find(|g| &*g.key == key)
    }
}

/// What does not change while the PC runs.
#[derive(Clone, Debug, Default)]
pub struct Hard {
    pub cpu: String,
    pub cores: usize,
    pub threads: usize,
    pub base_mhz: u32,
    pub l2: u64,
    pub l3: u64,
    pub virt: bool,
    pub ram_mhz: u32,
    pub ram_kind: &'static str,
    pub ram_used: usize,
    pub ram_slots: usize,
    pub installed: u64,
}

// ------------------------------------------------------------ shared with the window

pub struct Shared {
    pub snap: Mutex<Arc<Snap>>,
    pub trail: Mutex<crate::trail::Trail>,
    pub hard: Hard,
    /// milliseconds between readings; 0 is paused
    pub every: AtomicU64,
    /// somebody is looking
    pub seen: AtomicBool,
    pub kick: AtomicBool,
    pub net_each: AtomicBool,
}

/// `each` hears of every reading, and whether somebody is looking.
pub fn start(every: u64, seen: bool, demo: bool, each: impl Fn(&Snap, bool) + Send + 'static) -> Arc<Shared> {
    let s = Arc::new(Shared {
        snap: Default::default(),
        trail: Mutex::new(crate::trail::Trail::load()),
        hard: hard(),
        every: AtomicU64::new(every),
        seen: AtomicBool::new(seen),
        kick: AtomicBool::new(false),
        net_each: AtomicBool::new(false),
    });
    let t = s.clone();
    std::thread::Builder::new()
        .name("probe".into())
        .spawn(move || {
            let mut p = Probe::new(t.clone());
            let mut saved = Instant::now();
            if demo {
                // an hour of it, ready made
                let mut tr = t.trail.lock().unwrap();
                (tr.days, tr.hour) = Default::default();
                let t0 = crate::trail::now();
                for i in 0..1800u64 {
                    let s = crate::demo::snap(i + 2, i as f64 * 2.0);
                    tr.add_at(&s, t0 - 3600 + i as i64 * 2, s.procs.iter().find(|p| &*p.name == if i % 700 < 420 { "Meadow.exe" } else { "msedge.exe" }).map(|p| p.pid));
                }
            }
            loop {
                let at = Instant::now();
                let every = t.every.load(Relaxed);
                let seen = t.seen.load(Relaxed);
                if every > 0 || p.n < 3 {
                    let snap = Arc::new(if demo {
                        p.n += 1;
                        crate::demo::snap(p.n + 1, 3600.0 + p.n as f64)
                    } else {
                        p.read(seen)
                    });
                    t.trail.lock().unwrap().add(&snap);
                    *t.snap.lock().unwrap() = snap.clone();
                    each(&snap, seen);
                }
                if saved.elapsed() > Duration::from_secs(300) {
                    saved = Instant::now();
                    t.trail.lock().unwrap().save();
                }
                // the first readings follow quickly: speeds need two of them
                let gap = if p.n < 3 { 350 } else if seen { every.max(250) } else { 2000 };
                while at.elapsed() < Duration::from_millis(gap) && !t.kick.swap(false, Relaxed) {
                    let left = Duration::from_millis(gap).saturating_sub(at.elapsed());
                    std::thread::sleep(left.min(Duration::from_millis(if seen { 50 } else { 250 })));
                }
            }
        })
        .unwrap();
    s
}

// ------------------------------------------------------------ reading

struct Before {
    cpu: i64,
    read: u64,
    write: u64,
}
struct Probe {
    shared: Arc<Shared>,
    n: u64,
    buf: Vec<u64>,
    at: Instant,
    before: HashMap<(u32, i64), Before>,
    cores: Vec<[i64; 3]>,
    paths: HashMap<(u32, i64), Arc<str>>,
    names: HashMap<String, Arc<str>>,
    infos: HashMap<Arc<str>, Arc<Info>>,
    owns: HashMap<(u32, i64), Arc<Own>>,
    eco: HashSet<(u32, i64)>,
    services: HashMap<u32, Vec<Arc<str>>>,
    volumes: Vec<(String, String)>,
    pdh: Option<Pdh>,
    nets: HashMap<u64, (u64, u64)>,
    drives: Vec<Disk>,
    nvml: Option<Nvml>,
    etw: Option<Arc<Wire>>,
    blank: Arc<Info>,
}
fn wide(p: *const u16, bytes: u16) -> String {
    if p.is_null() { String::new() } else { String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, bytes as usize / 2) }) }
}
/// Everything the kernel knows of one kind, in a buffer that grows until it fits.
fn ask(class: u32, buf: &mut Vec<u64>) -> bool {
    for _ in 0..8 {
        let mut need = 0;
        let r = unsafe { NtQuerySystemInformation(class, buf.as_mut_ptr() as _, (buf.len() * 8) as u32, &mut need) };
        if r == 0 {
            return true;
        }
        if r != 0xC000_0004u32 as i32 {
            return false;
        }
        buf.resize((need as usize / 8) * 5 / 4 + 1024, 0);
    }
    false
}

impl Probe {
    fn new(shared: Arc<Shared>) -> Self {
        let wire = Wire::start();
        shared.net_each.store(wire.is_some(), Relaxed);
        Probe {
            shared,
            n: 0,
            buf: vec![0; 128 * 1024],
            at: Instant::now(),
            before: HashMap::new(),
            cores: vec![],
            paths: HashMap::new(),
            names: HashMap::new(),
            infos: HashMap::new(),
            owns: HashMap::new(),
            eco: HashSet::new(),
            services: HashMap::new(),
            volumes: volumes(),
            pdh: Pdh::new(),
            nets: HashMap::new(),
            drives: vec![],
            nvml: Nvml::new(),
            etw: wire,
            blank: Default::default(),
        }
    }
    fn read(&mut self, seen: bool) -> Snap {
        let t0 = Instant::now();
        let dt = self.at.elapsed().as_secs_f64().max(0.001);
        self.at = t0;
        self.n += 1;
        let mut s = Snap { n: self.n, up: unsafe { GetTickCount64() } / 1000, net_each: self.etw.is_some(), ..Default::default() };
        self.cores(&mut s);
        self.memory(&mut s);
        let mut wins = windows();
        if self.n % 8 == 1 {
            self.services = services_by_pid();
            self.drives = drives();
        }
        let gpu = match &mut self.pdh {
            Some(p) => p.read(&mut s, seen || self.n % 3 == 0),
            None => Default::default(),
        };
        if s.disks.is_empty() {
            s.disks = self.drives.iter().take(1).cloned().collect();
        }
        for d in &mut s.disks {
            // "0 C: D:" is one disk with two letters on it
            let mine = self.drives.iter().filter(|v| d.name.contains(&v.name));
            for v in mine {
                d.total += v.total;
                d.free += v.free;
                if d.model.is_empty() {
                    d.model = v.model.clone();
                }
            }
        }
        self.network(&mut s, dt);
        if seen && let Some(n) = &self.nvml {
            n.read(&mut s.gpus);
        }
        self.processes(&mut s, dt, &mut wins, &gpu);
        group(&mut s);
        s.cost = t0.elapsed().as_secs_f32() * 1000.0;
        s
    }
    fn cores(&mut self, s: &mut Snap) {
        let n = self.shared.hard.threads.max(1);
        let mut b = vec![[0i64; 6]; n];
        let mut need = 0;
        if unsafe { NtQuerySystemInformation(8, b.as_mut_ptr() as _, (n * 48) as u32, &mut need) } != 0 {
            return;
        }
        let now: Vec<[i64; 3]> = b.iter().map(|c| [c[0], c[1], c[2]]).collect();
        if self.cores.len() == n {
            let (mut idle, mut all, mut kern) = (0, 0, 0);
            for (a, b) in self.cores.iter().zip(&now) {
                let (i, k, u) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
                (idle, all, kern) = (idle + i, all + k + u, kern + k - i);
                s.cores.push(if k + u > 0 { (100.0 * (1.0 - i as f32 / (k + u) as f32)).clamp(0.0, 100.0) } else { 0.0 });
            }
            if all > 0 {
                s.cpu = (100.0 * (1.0 - idle as f32 / all as f32)).clamp(0.0, 100.0);
                s.kernel = (100.0 * kern as f32 / all as f32).clamp(0.0, 100.0);
            }
        } else {
            s.cores = vec![0.0; n];
        }
        self.cores = now;
    }
    fn memory(&mut self, s: &mut Snap) {
        unsafe {
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            let _ = GlobalMemoryStatusEx(&mut m);
            let mut p = PERFORMANCE_INFORMATION::default();
            let _ = GetPerformanceInfo(&mut p, size_of::<PERFORMANCE_INFORMATION>() as u32);
            let k = p.PageSize as u64;
            s.mem = Mem {
                total: m.ullTotalPhys,
                free: m.ullAvailPhys,
                cached: p.SystemCache as u64 * k,
                commit: p.CommitTotal as u64 * k,
                commit_limit: p.CommitLimit as u64 * k,
                paged: p.KernelPaged as u64 * k,
                nonpaged: p.KernelNonpaged as u64 * k,
                squeezed: 0,
            };
            (s.threads, s.handles) = (p.ThreadCount, p.HandleCount);
        }
    }
    fn network(&mut self, s: &mut Snap, dt: f64) {
        unsafe {
            let mut t = std::ptr::null_mut();
            if GetIfTable2(&mut t).is_err() || t.is_null() {
                return;
            }
            let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
            for r in rows {
                // real cards that are up; filters and tunnels count the same bytes again
                let flags = r.InterfaceAndOperStatusFlags._bitfield;
                let (hardware, filter) = (flags & 1 != 0, flags & 2 != 0);
                if !hardware || filter || r.OperStatus.0 != 1 {
                    continue;
                }
                let id = r.InterfaceLuid.Value;
                let old = self.nets.insert(id, (r.InOctets, r.OutOctets));
                let (down, up) = old.map_or((0.0, 0.0), |(i, o)| (r.InOctets.saturating_sub(i) as f64 / dt, r.OutOctets.saturating_sub(o) as f64 / dt));
                let text = |v: &[u16]| String::from_utf16_lossy(&v[..v.iter().position(|c| *c == 0).unwrap_or(v.len())]);
                s.nets.push(Net { name: text(&r.Alias), card: text(&r.Description), wifi: r.Type == 71, down, up, speed: r.ReceiveLinkSpeed, got: r.InOctets, sent: r.OutOctets });
            }
            FreeMibTable(t as _);
            // the one that is in use comes first
            s.nets.sort_by_key(|n| std::cmp::Reverse(n.got));
        }
    }
    fn processes(&mut self, s: &mut Snap, dt: f64, wins: &mut HashMap<u32, Vec<(isize, Arc<str>, bool)>>, gpu: &HashMap<u32, (f32, u64)>) {
        if !ask(5, &mut self.buf) {
            return;
        }
        let per = 100.0 / (dt * 1e7 * self.shared.hard.threads.max(1) as f64);
        let budget = Instant::now();
        let mut before = HashMap::with_capacity(self.before.len() + 16);
        let wire = self.etw.as_ref().map(|w| w.take());
        let base = self.buf.as_ptr() as *const u8;
        let mut at = 0usize;
        loop {
            let p = unsafe { base.add(at) };
            let g = |o: usize| unsafe { (p.add(o) as *const i64).read_unaligned() };
            let g4 = |o: usize| unsafe { (p.add(o) as *const u32).read_unaligned() };
            let pid = g(80) as u32;
            let born = g(32);
            let key = (pid, born);
            let (user, kernel) = (g(40), g(48));
            let (read, write) = (g(232) as u64, g(240) as u64);
            let old = self.before.get(&key);
            let cpu = old.map_or(0.0, |b| ((user + kernel - b.cpu) as f64 * per).clamp(0.0, 100.0)) as f32;
            let rate = |a: u64, b: u64| a.saturating_sub(b) as f64 / dt;
            let (r, w) = old.map_or((0.0, 0.0), |b| (rate(read, b.read), rate(write, b.write)));
            before.insert(key, Before { cpu: user + kernel, read, write });
            let raw = unsafe { wide((p.add(64) as *const *const u16).read_unaligned(), (p.add(56) as *const u16).read_unaligned()) };
            let raw = if pid == 0 { "System Idle Process".to_string() } else { raw };
            let name = self.names.entry(raw).or_insert_with_key(|k| k.as_str().into()).clone();
            let threads = g4(4);
            // paused: every thread waits because somebody suspended it
            let paused = threads > 0
                && (0..threads as usize).all(|i| {
                    let t = 256 + 80 * i;
                    g4(t + 68) == 5 && g4(t + 72) == 5
                });
            if pid != 0 {
                let path = match self.paths.get(&key) {
                    Some(p) => p.clone(),
                    None => {
                        let v: Arc<str> = path_of(pid, &self.volumes).into();
                        self.paths.insert(key, v.clone());
                        v
                    }
                };
                let info = match self.infos.get(&path) {
                    Some(i) => i.clone(),
                    None if path.is_empty() => self.blank.clone(),
                    // reading a file takes a moment: what does not fit now comes with the next reading
                    None if budget.elapsed().as_millis() > 220 => self.blank.clone(),
                    None => {
                        let i = Arc::new(version(&path));
                        self.infos.insert(path.clone(), i.clone());
                        i
                    }
                };
                let own = self.owns.entry(key).or_insert_with(|| Arc::new(own(pid))).clone();
                let mut hung = false;
                let windows = wins
                    .remove(&pid)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(h, t, bad)| {
                        hung |= bad;
                        (h, t)
                    })
                    .collect();
                if self.n % 5 == 2 {
                    if eco(pid) { self.eco.insert(key) } else { self.eco.remove(&key) };
                }
                let (gu, gm) = gpu.get(&pid).copied().unwrap_or_default();
                let private = g(8) as u64;
                if &*name == "Memory Compression" {
                    s.mem.squeezed = g(144) as u64;
                }
                s.procs.push(Proc {
                    pid,
                    parent: g(88) as u32,
                    born,
                    name,
                    path,
                    info,
                    own,
                    cpu,
                    cpu_time: user + kernel,
                    mem: private,
                    working: g(144) as u64,
                    commit: g(200) as u64,
                    read: r,
                    write: w,
                    net: wire.as_ref().and_then(|w| w.get(&pid)).map_or(0.0, |b| *b as f64 / dt),
                    gpu: gu,
                    vram: gm,
                    threads,
                    handles: g4(96),
                    priority: g4(72) as i32,
                    session: g4(100),
                    paused,
                    hung,
                    eco: self.eco.contains(&key),
                    windows,
                    services: self.services.get(&pid).cloned().unwrap_or_default(),
                });
            }
            let next = g4(0) as usize;
            if next == 0 {
                break;
            }
            at += next;
        }
        self.paths.retain(|k, _| before.contains_key(k));
        self.owns.retain(|k, _| before.contains_key(k));
        self.eco.retain(|k| before.contains_key(k));
        self.before = before;
    }
}
fn path_of(pid: u32, volumes: &[(String, String)]) -> String {
    if pid <= 4 {
        return String::new();
    }
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut b = [0u16; 1024];
            let mut n = b.len() as u32;
            let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
            let _ = CloseHandle(h);
            if ok {
                return String::from_utf16_lossy(&b[..n as usize]);
            }
        }
        // processes nobody may open still have a name the kernel gives away
        #[repr(C)]
        struct Ask {
            pid: usize,
            len: u16,
            max: u16,
            buf: *mut u16,
        }
        let mut b = [0u16; 1024];
        let mut a = Ask { pid: pid as usize, len: 0, max: 2048, buf: b.as_mut_ptr() };
        let mut need = 0;
        if NtQuerySystemInformation(88, &mut a as *mut _ as _, size_of::<Ask>() as u32, &mut need) != 0 {
            return String::new();
        }
        let p = String::from_utf16_lossy(&b[..(a.len as usize / 2).min(1024)]);
        volumes.iter().find_map(|(d, l)| p.strip_prefix(d.as_str()).filter(|r| r.starts_with('\\')).map(|r| format!("{l}{r}"))).unwrap_or_default()
    }
}
/// Every window somebody can see, by process: handle, title, not answering.
fn windows() -> HashMap<u32, Vec<(isize, Arc<str>, bool)>> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> windows::core::BOOL {
        unsafe {
            let m = &mut *(l.0 as *mut HashMap<u32, Vec<(isize, Arc<str>, bool)>>);
            if !IsWindowVisible(h).as_bool() || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
                return true.into();
            }
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 {
                return true.into();
            }
            let mut cloaked = 0u32;
            let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWA_CLOAKED, &mut cloaked as *mut u32 as _, 4);
            // 2: Windows hides it itself, as it does with sleeping store apps
            if cloaked & 2 != 0 {
                return true.into();
            }
            let mut b = [0u16; 200];
            let n = InternalGetWindowText(h, &mut b) as usize;
            if n == 0 {
                return true.into();
            }
            let title = String::from_utf16_lossy(&b[..n]);
            if title == "Program Manager" {
                return true.into();
            }
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            m.entry(pid).or_default().push((h.0 as isize, title.into(), IsHungAppWindow(h).as_bool()));
            true.into()
        }
    }
    let mut m = HashMap::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut m as *mut _ as isize)) };
    m
}
fn eco(pid: u32) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut s = PROCESS_POWER_THROTTLING_STATE { Version: 1, ..Default::default() };
        let ok = GetProcessInformation(h, ProcessPowerThrottling, &mut s as *mut _ as _, size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32).is_ok();
        let _ = CloseHandle(h);
        ok && s.ControlMask & s.StateMask & 1 != 0
    }
}
/// Command line, user, rights: never changes, so it is read once.
fn own(pid: u32) -> Own {
    use windows::Win32::Security::*;
    let mut o = Own::default();
    if pid <= 4 {
        o.user = "SYSTEM".into();
        return o;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return o };
        let mut b = vec![0u64; 512];
        let mut need = 0;
        let mut r = NtQueryInformationProcess(h, 60, b.as_mut_ptr() as _, 4096, &mut need);
        if r == 0xC000_0004u32 as i32 && need < 1 << 20 {
            b.resize(need as usize / 8 + 2, 0);
            r = NtQueryInformationProcess(h, 60, b.as_mut_ptr() as _, (b.len() * 8) as u32, &mut need);
        }
        if r == 0 {
            o.cmd = wide(b[1] as *const u16, b[0] as u16);
        }
        let mut w = windows::core::BOOL(0);
        let _ = IsWow64Process(h, &mut w);
        o.bits32 = w.as_bool();
        let mut t = HANDLE::default();
        if OpenProcessToken(h, TOKEN_QUERY, &mut t).is_ok() {
            let mut n = 0;
            let mut b = [0u64; 64];
            if GetTokenInformation(t, TokenUser, Some(b.as_mut_ptr() as _), 512, &mut n).is_ok() {
                let u = &*(b.as_ptr() as *const TOKEN_USER);
                let (mut a, mut d) = ([0u16; 128], [0u16; 128]);
                let (mut an, mut dn, mut k) = (128, 128, SID_NAME_USE::default());
                if LookupAccountSidW(None, u.User.Sid, Some(PWSTR(a.as_mut_ptr())), &mut an, Some(PWSTR(d.as_mut_ptr())), &mut dn, &mut k).is_ok() {
                    o.user = String::from_utf16_lossy(&a[..an as usize]);
                }
            }
            let mut e = TOKEN_ELEVATION::default();
            if GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as _), 4, &mut n).is_ok() {
                o.admin = e.TokenIsElevated != 0;
            }
            let _ = CloseHandle(t);
        }
        let _ = CloseHandle(h);
    }
    o
}
/// What a program says about itself.
pub fn version(path: &str) -> Info {
    unsafe {
        let f = HSTRING::from(path);
        let n = GetFileVersionInfoSizeW(&f, None);
        if n == 0 {
            return Info::default();
        }
        let mut b = vec![0u64; n as usize / 8 + 1];
        if GetFileVersionInfoW(&f, None, n, b.as_mut_ptr() as _).is_err() {
            return Info::default();
        }
        let (mut p, mut l) = (std::ptr::null_mut(), 0u32);
        let mut langs = vec![];
        if VerQueryValueW(b.as_ptr() as _, w!("\\VarFileInfo\\Translation"), &mut p, &mut l).as_bool() && !p.is_null() {
            let v = std::slice::from_raw_parts(p as *const u16, l as usize / 2);
            langs.extend(v.chunks_exact(2).map(|c| format!("{:04x}{:04x}", c[0], c[1])));
        }
        langs.extend(["040904b0".into(), "040904e4".into(), "000004b0".into()]);
        let get = |what: &str| {
            for lang in &langs {
                let (mut p, mut l) = (std::ptr::null_mut(), 0u32);
                if VerQueryValueW(b.as_ptr() as _, &HSTRING::from(format!("\\StringFileInfo\\{lang}\\{what}")), &mut p, &mut l).as_bool() && l > 1 {
                    let s = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, l as usize));
                    let s = s.split('\0').next().unwrap_or("").trim().to_string();
                    if !s.is_empty() {
                        return s;
                    }
                }
            }
            String::new()
        };
        Info { desc: get("FileDescription"), company: get("CompanyName"), version: get("ProductVersion") }
    }
}
fn letters() -> Vec<String> {
    let m = unsafe { GetLogicalDrives() };
    (0..26).filter(|i| m >> i & 1 == 1).map(|i| format!("{}:", (b'A' + i as u8) as char)).collect()
}
fn volumes() -> Vec<(String, String)> {
    letters()
        .into_iter()
        .filter_map(|l| {
            let mut b = [0u16; 512];
            let n = unsafe { QueryDosDeviceW(&HSTRING::from(l.as_str()), Some(&mut b)) } as usize;
            (n > 0).then(|| (String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(n)]), l))
        })
        .collect()
}
fn drives() -> Vec<Disk> {
    letters()
        .into_iter()
        .filter_map(|l| unsafe {
            let root = HSTRING::from(format!("{l}\\"));
            if GetDriveTypeW(&root) != 3 {
                return None;
            }
            let (mut free, mut total) = (0, 0);
            GetDiskFreeSpaceExW(&root, None, Some(&mut total), Some(&mut free)).ok()?;
            Some(Disk { model: if spins(&l) { "Hard disk".into() } else { "SSD".into() }, name: l, total, free, ..Default::default() })
        })
        .collect()
}
/// A disk that has to turn is a hard disk.
fn spins(letter: &str) -> bool {
    use windows::Win32::System::IO::DeviceIoControl;
    unsafe {
        let Ok(h) = CreateFileW(&HSTRING::from(format!("\\\\.\\{letter}")), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None) else { return false };
        // StorageDeviceSeekPenaltyProperty
        let q = [7u32, 0, 0];
        let mut out = [0u8; 12];
        let mut n = 0;
        let ok = DeviceIoControl(h, 0x2D1400, Some(q.as_ptr() as _), 12, Some(out.as_mut_ptr() as _), 12, Some(&mut n), None).is_ok();
        let _ = CloseHandle(h);
        ok && out[8] != 0
    }
}
fn services_by_pid() -> HashMap<u32, Vec<Arc<str>>> {
    let mut m: HashMap<u32, Vec<Arc<str>>> = HashMap::new();
    for s in crate::act::services_raw() {
        if s.pid != 0 {
            m.entry(s.pid).or_default().push(s.title.as_str().into());
        }
    }
    m
}

/// Just the number, name and place of a process; the rest is empty.
pub fn blank(pid: u32, name: &str, path: &str) -> Proc {
    Proc {
        pid,
        parent: 0,
        born: 0,
        name: name.into(),
        path: path.into(),
        info: Default::default(),
        own: Default::default(),
        cpu: 0.0,
        cpu_time: 0,
        mem: 0,
        working: 0,
        commit: 0,
        read: 0.0,
        write: 0.0,
        net: 0.0,
        gpu: 0.0,
        vram: 0,
        threads: 1,
        handles: 0,
        priority: 8,
        session: 1,
        paused: false,
        hung: false,
        eco: false,
        windows: vec![],
        services: vec![],
    }
}
/// One process by number, if it is still the same one.
pub fn one(pid: u32, born: i64) -> Option<Proc> {
    let mut b = vec![0; 128 * 1024];
    if !ask(5, &mut b) {
        return None;
    }
    let base = b.as_ptr() as *const u8;
    let mut at = 0;
    loop {
        let p = unsafe { base.add(at) };
        let g = |o: usize| unsafe { (p.add(o) as *const i64).read_unaligned() };
        if g(80) as u32 == pid && g(32) == born {
            let name = unsafe { wide((p.add(64) as *const *const u16).read_unaligned(), (p.add(56) as *const u16).read_unaligned()) };
            return Some(Proc { born, parent: g(88) as u32, ..blank(pid, &name, &path_of(pid, &volumes())) });
        }
        match unsafe { (p as *const u32).read_unaligned() } {
            0 => return None,
            n => at += n as usize,
        }
    }
}

// ------------------------------------------------------------ which belong together

pub fn group(s: &mut Snap) {
    let at: HashMap<u32, usize> = s.procs.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    // follow each process up to the program it belongs to
    let root = |i: usize| {
        let mut i = i;
        for _ in 0..32 {
            let p = &s.procs[i];
            let Some(&u) = at.get(&p.parent) else { break };
            let q = &s.procs[u];
            // the number of a parent long gone may have been given to somebody else
            if u == i || q.born > p.born || q.pid <= 4 {
                break;
            }
            let shell = know::stem(&q.name) == "explorer" || know::stem(&q.name) == "svchost" || know::stem(&q.name) == "services";
            let mine = p.path == q.path && !p.path.is_empty() || know::same_home(&p.path, &q.path) || know::helper(&p.name) && !shell;
            if !mine {
                break;
            }
            i = u;
        }
        i
    };
    let roots: Vec<usize> = (0..s.procs.len()).map(root).collect();
    let mut order: Vec<(Arc<str>, Vec<usize>)> = vec![];
    let mut seat: HashMap<Arc<str>, usize> = HashMap::new();
    for (i, r) in roots.iter().enumerate() {
        let p = &s.procs[*r];
        let key: Arc<str> = if p.path.is_empty() { p.name.to_lowercase().into() } else { p.path.to_lowercase().into() };
        let n = *seat.entry(key.clone()).or_insert_with(|| {
            order.push((key, vec![]));
            order.len() - 1
        });
        if i == *r { order[n].1.insert(0, i) } else { order[n].1.push(i) }
    }
    s.groups = order
        .into_iter()
        .map(|(key, v)| {
            let first = &s.procs[v[0]];
            let all = || v.iter().map(|i| &s.procs[*i]);
            let shown = all().any(|p| !p.windows.is_empty());
            let system = know::in_windows(&first.path) || first.path.is_empty();
            let stem = know::stem(&first.name);
            let kind = if shown && !(system && ["textinputhost", "shellexperiencehost", "searchhost", "applicationframehost"].contains(&stem.as_str())) {
                Kind::App
            } else if system {
                Kind::Windows
            } else {
                Kind::Back
            };
            let k = know::known(&first.name).filter(|_| system || !know::in_windows(&first.path));
            Group {
                name: first.title().into(),
                path: first.path.clone(),
                kind,
                cpu: all().map(|p| p.cpu).sum(),
                mem: all().map(|p| p.mem).sum(),
                disk: all().map(|p| p.disk()).sum(),
                net: all().map(|p| p.net).sum(),
                gpu: all().map(|p| p.gpu).fold(0.0, |a, b| (a + b).min(100.0)),
                hung: all().any(|p| p.hung),
                paused: all().all(|p| p.paused) && !v.is_empty(),
                eco: all().any(|p| p.eco),
                safe: know::safe(&first.name, &first.path),
                what: k.map_or("", |k| k.1).into(),
                procs: v,
                key,
            }
        })
        .collect();
}

// ------------------------------------------------------------ Windows' own counters: disks, graphics, clock speed

struct Pdh {
    q: PDH_HQUERY,
    clock: PDH_HCOUNTER,
    disk: [PDH_HCOUNTER; 4],
    engine: PDH_HCOUNTER,
    vram: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
    each: PDH_HCOUNTER,
    buf: Vec<u64>,
    last: HashMap<u32, (f32, u64)>,
    gpus: Vec<Gpu>,
    known: Vec<(String, String, u64)>,
    base: f32,
}
impl Pdh {
    fn new() -> Option<Pdh> {
        unsafe {
            let mut q = PDH_HQUERY::default();
            if PdhOpenQueryW(None, 0, &mut q) != 0 {
                return None;
            }
            let add = |p: &str| {
                let mut c = PDH_HCOUNTER::default();
                PdhAddEnglishCounterW(q, &HSTRING::from(p), 0, &mut c);
                c
            };
            let p = Pdh {
                clock: add("\\Processor Information(_Total)\\% Processor Performance"),
                disk: [add("\\PhysicalDisk(*)\\% Idle Time"), add("\\PhysicalDisk(*)\\Disk Read Bytes/sec"), add("\\PhysicalDisk(*)\\Disk Write Bytes/sec"), add("\\PhysicalDisk(*)\\Avg. Disk sec/Transfer")],
                engine: add("\\GPU Engine(*)\\Utilization Percentage"),
                vram: add("\\GPU Adapter Memory(*)\\Dedicated Usage"),
                shared: add("\\GPU Adapter Memory(*)\\Shared Usage"),
                each: add("\\GPU Process Memory(*)\\Dedicated Usage"),
                q,
                buf: vec![],
                last: HashMap::new(),
                gpus: vec![],
                known: cards(),
                base: base_mhz() as f32,
            };
            PdhCollectQueryData(q);
            Some(p)
        }
    }
    fn list(&mut self, c: PDH_HCOUNTER) -> Vec<(String, f64)> {
        unsafe {
            let (mut size, mut n) = (0, 0);
            // more than 100 is a real answer for a processor above its base speed
            let f = PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000);
            if PdhGetFormattedCounterArrayW(c, f, &mut size, &mut n, None) != 0x8000_07D2 {
                return vec![];
            }
            self.buf.resize(size as usize / 8 + 1, 0);
            if PdhGetFormattedCounterArrayW(c, f, &mut size, &mut n, Some(self.buf.as_mut_ptr() as _)) != 0 {
                return vec![];
            }
            std::slice::from_raw_parts(self.buf.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W, n as usize).iter().filter(|i| i.FmtValue.CStatus <= 1).map(|i| (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue)).collect()
        }
    }
    fn read(&mut self, s: &mut Snap, all: bool) -> HashMap<u32, (f32, u64)> {
        if unsafe { PdhCollectQueryData(self.q) } != 0 {
            return self.last.clone();
        }
        s.mhz = self.list(self.clock).first().map_or(self.base, |v| self.base * v.1 as f32 / 100.0);
        let [idle, read, write, wait] = self.disk;
        for (n, v) in self.list(idle) {
            if n != "_Total" {
                s.disks.push(Disk { name: n, busy: (100.0 - v as f32).clamp(0.0, 100.0), ..Default::default() });
            }
        }
        for (c, k) in [(read, 0), (write, 1), (wait, 2)] {
            for (n, v) in self.list(c) {
                if let Some(d) = s.disks.iter_mut().find(|d| d.name == n) {
                    match k {
                        0 => d.read = v,
                        1 => d.write = v,
                        _ => d.wait_ms = v * 1000.0,
                    }
                }
            }
        }
        s.disks.sort_by(|a, b| a.name.cmp(&b.name));
        if all {
            // "pid_1234_luid_0x0_0x1_phys_0_eng_3_engtype_3D"
            let mut card: Vec<(String, HashMap<String, f32>)> = vec![];
            let mut own: HashMap<u32, HashMap<String, f32>> = HashMap::new();
            for (n, v) in self.list(self.engine) {
                let v = v as f32;
                let pid = n.strip_prefix("pid_").and_then(|r| r.split('_').next()).and_then(|p| p.parse().ok()).unwrap_or(0u32);
                let (Some(l), Some(t)) = (between(&n, "luid_", "_phys"), n.find("engtype_")) else { continue };
                // makers write them differently: "VideoDecode", "Video Decode 1"
                let kind = n[t + 8..].replace([' ', '_'], "").trim_end_matches(|c: char| c.is_ascii_digit() && !n.ends_with("3D")).to_string();
                let e = between(&n, "eng_", "_engtype").unwrap_or_default();
                if v > 0.0 {
                    *own.entry(pid).or_default().entry(format!("{l}{e}")).or_default() += v;
                }
                let i = card.iter().position(|c| c.0 == l).unwrap_or_else(|| {
                    card.push((l.clone(), HashMap::new()));
                    card.len() - 1
                });
                *card[i].1.entry(format!("{e}|{kind}")).or_default() += v;
            }
            let mut out: HashMap<u32, (f32, u64)> = own.into_iter().map(|(p, m)| (p, (m.values().copied().fold(0.0, f32::max).min(100.0), 0))).collect();
            for (n, v) in self.list(self.each) {
                if let Some(pid) = n.strip_prefix("pid_").and_then(|r| r.split('_').next()).and_then(|p| p.parse::<u32>().ok()) {
                    out.entry(pid).or_default().1 += v as u64;
                }
            }
            let (used, shared) = (self.list(self.vram), self.list(self.shared));
            self.gpus.clear();
            for (l, engines) in card {
                let of = |v: &Vec<(String, f64)>| v.iter().filter(|x| x.0.contains(&l)).map(|x| x.1 as u64).sum::<u64>();
                let Some((_, name, total)) = self.known.iter().find(|k| l.eq_ignore_ascii_case(&k.0)) else { continue };
                let mut kinds: HashMap<String, f32> = HashMap::new();
                for (k, v) in engines {
                    let kind = k.split_once('|').map_or("", |k| k.1).to_string();
                    let e = kinds.entry(kind).or_default();
                    *e = e.max(v.min(100.0));
                }
                let mut engines: Vec<(String, f32)> = kinds.into_iter().filter(|k| !k.0.is_empty()).collect();
                let rank = |n: &str| ["3D", "Copy", "VideoDecode", "VideoEncode", "Compute"].iter().position(|k| n.starts_with(k)).unwrap_or(9);
                engines.sort_by(|a, b| rank(&a.0).cmp(&rank(&b.0)).then(a.0.cmp(&b.0)));
                self.gpus.push(Gpu { name: name.clone(), busy: engines.iter().map(|e| e.1).fold(0.0, f32::max), engines, vram: of(&used), shared: of(&shared), vram_total: *total, ..Default::default() });
            }
            self.gpus.sort_by_key(|g| std::cmp::Reverse(g.vram_total));
            self.last = out;
        }
        s.gpus = self.gpus.clone();
        self.last.clone()
    }
}
fn between(s: &str, a: &str, b: &str) -> Option<String> {
    let i = s.find(a)? + a.len();
    Some(s[i..].split(b).next()?.to_string())
}
/// Graphics cards Windows knows: the name counters use, the real name, its own memory.
fn cards() -> Vec<(String, String, u64)> {
    use winreg::{RegKey, enums::*};
    let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("SOFTWARE\\Microsoft\\DirectX") else { return vec![] };
    k.enum_keys()
        .flatten()
        .filter_map(|n| {
            let c = k.open_subkey(n).ok()?;
            let id: u64 = c.get_value("AdapterLuid").ok()?;
            let name: String = c.get_value("Description").ok()?;
            let own: u64 = c.get_value("DedicatedVideoMemory").unwrap_or(0);
            (!name.contains("Basic Render")).then(|| (format!("0x{:08X}_0x{:08X}", id >> 32, id as u32), name, own))
        })
        .collect()
}

// ------------------------------------------------------------ NVIDIA: temperature, power, fan

type Dev = *mut c_void;
struct Nvml {
    dev: Dev,
    temp: unsafe extern "C" fn(Dev, u32, *mut u32) -> i32,
    power: unsafe extern "C" fn(Dev, *mut u32) -> i32,
    fan: unsafe extern "C" fn(Dev, *mut u32) -> i32,
    clock: unsafe extern "C" fn(Dev, u32, *mut u32) -> i32,
    driver: String,
}
impl Nvml {
    fn new() -> Option<Nvml> {
        use windows::Win32::System::LibraryLoader::*;
        unsafe {
            // only the copy the driver put in System32
            let l = LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            macro_rules! f {
                ($n:literal) => {
                    std::mem::transmute(GetProcAddress(l, windows::core::s!($n))?)
                };
            }
            let init: unsafe extern "C" fn() -> i32 = f!("nvmlInit_v2");
            let get: unsafe extern "C" fn(u32, *mut Dev) -> i32 = f!("nvmlDeviceGetHandleByIndex_v2");
            let ver: unsafe extern "C" fn(*mut u8, u32) -> i32 = f!("nvmlSystemGetDriverVersion");
            if init() != 0 {
                return None;
            }
            let mut dev = std::ptr::null_mut();
            if get(0, &mut dev) != 0 {
                return None;
            }
            let mut b = [0u8; 80];
            ver(b.as_mut_ptr(), 80);
            let driver = String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]).into_owned();
            Some(Nvml { dev, temp: f!("nvmlDeviceGetTemperature"), power: f!("nvmlDeviceGetPowerUsage"), fan: f!("nvmlDeviceGetFanSpeed"), clock: f!("nvmlDeviceGetClockInfo"), driver })
        }
    }
    fn read(&self, g: &mut [Gpu]) {
        let Some(g) = g.iter_mut().find(|g| g.name.contains("NVIDIA")) else { return };
        unsafe {
            let mut v = 0;
            if (self.temp)(self.dev, 0, &mut v) == 0 {
                g.temp = v;
            }
            if (self.power)(self.dev, &mut v) == 0 {
                g.watts = v as f32 / 1000.0;
            }
            if (self.fan)(self.dev, &mut v) == 0 {
                g.fan = v;
            }
            if (self.clock)(self.dev, 0, &mut v) == 0 {
                g.clock = v;
            }
        }
        g.driver = self.driver.clone();
    }
}

// ------------------------------------------------------------ network by program (administrators only)

/// Listens to the kernel's network events. Windows gives them to administrators only; without it, Pulse says so.
pub struct Wire(Mutex<HashMap<u32, u64>>);
static WIRE: std::sync::OnceLock<Arc<Wire>> = std::sync::OnceLock::new();
impl Wire {
    fn take(&self) -> HashMap<u32, u64> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
    fn start() -> Option<Arc<Wire>> {
        use windows::Win32::System::Diagnostics::Etw::*;
        if !crate::system::elevated() {
            return None;
        }
        unsafe extern "system" fn event(e: *mut EVENT_RECORD) {
            unsafe {
                let e = &*e;
                // sent and received, TCP and UDP, both kinds of address
                if e.UserDataLength < 8 || !matches!(e.EventHeader.EventDescriptor.Id, 10 | 11 | 26 | 27 | 42 | 43 | 58 | 59) {
                    return;
                }
                let d = e.UserData as *const u32;
                let (pid, size) = (d.read_unaligned(), d.add(1).read_unaligned());
                if let Some(w) = WIRE.get() {
                    *w.0.lock().unwrap().entry(pid).or_default() += size as u64;
                }
            }
        }
        const NAME: &str = "Pulse network";
        const KERNEL_NETWORK: windows::core::GUID = windows::core::GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88);
        unsafe {
            let name = HSTRING::from(NAME);
            let head = size_of::<EVENT_TRACE_PROPERTIES>();
            let mut b = vec![0u64; (head + 128) / 8 + 1];
            let fill = |b: &mut Vec<u64>| {
                b.fill(0);
                let p = &mut *(b.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES);
                p.Wnode.BufferSize = (head + 128) as u32;
                p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
                p.Wnode.ClientContext = 1;
                p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
                p.LoggerNameOffset = head as u32;
                p as *mut EVENT_TRACE_PROPERTIES
            };
            // one left behind by a run that was cut off
            let _ = ControlTraceW(CONTROLTRACE_HANDLE::default(), &name, fill(&mut b), EVENT_TRACE_CONTROL_STOP);
            let mut h = CONTROLTRACE_HANDLE::default();
            if StartTraceW(&mut h, &name, fill(&mut b)).is_err() {
                return None;
            }
            if EnableTraceEx2(h, &KERNEL_NETWORK, 1, 5, 0x30, 0, 0, None).is_err() {
                let _ = ControlTraceW(h, None, fill(&mut b), EVENT_TRACE_CONTROL_STOP);
                return None;
            }
            let w = WIRE.get_or_init(|| Arc::new(Wire(Default::default()))).clone();
            std::thread::spawn(move || {
                let mut name: Vec<u16> = NAME.encode_utf16().chain([0]).collect();
                let mut l = EVENT_TRACE_LOGFILEW { LoggerName: PWSTR(name.as_mut_ptr()), ..Default::default() };
                l.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
                l.Anonymous2.EventRecordCallback = Some(event);
                let t = OpenTraceW(&mut l);
                let _ = ProcessTrace(&[t], None, None);
            });
            Some(w)
        }
    }
}

// ------------------------------------------------------------ the PC itself

fn base_mhz() -> u32 {
    winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0").and_then(|k| k.get_value("~MHz")).unwrap_or(0)
}
fn hard() -> Hard {
    use winreg::{RegKey, enums::*};
    let mut h = Hard { base_mhz: base_mhz(), ..Default::default() };
    if let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0") {
        h.cpu = k.get_value::<String, _>("ProcessorNameString").unwrap_or_default().trim().to_string();
    }
    unsafe {
        h.threads = GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) as usize;
        h.virt = IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED).as_bool() || hypervisor();
        let mut n = 0;
        let _ = GetLogicalProcessorInformationEx(RelationAll, None, &mut n);
        let mut b = vec![0u64; n as usize / 8 + 1];
        if GetLogicalProcessorInformationEx(RelationAll, Some(b.as_mut_ptr() as _), &mut n).is_ok() {
            let mut at = 0;
            while at + 8 < n as usize {
                let p = &*((b.as_ptr() as *const u8).add(at) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX);
                if p.Relationship == RelationProcessorCore {
                    h.cores += 1;
                } else if p.Relationship == RelationCache {
                    let c = &p.Anonymous.Cache;
                    match c.Level {
                        2 => h.l2 += c.CacheSize as u64,
                        3 => h.l3 += c.CacheSize as u64,
                        _ => {}
                    }
                }
                at += (p.Size as usize).max(8);
            }
        }
        let mut kb = 0;
        if GetPhysicallyInstalledSystemMemory(&mut kb).is_ok() {
            h.installed = kb * 1024;
        }
        memory_sticks(&mut h);
    }
    h
}
/// Windows itself runs on its hypervisor when core isolation is on; then the firmware flag reads as off.
fn hypervisor() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        #[allow(unused_unsafe)]
        let r = unsafe { std::arch::x86_64::__cpuid(1) };
        r.ecx >> 31 & 1 == 1
    }
    #[cfg(not(target_arch = "x86_64"))]
    false
}
/// Speed, kind and slots from the firmware's own list.
fn memory_sticks(h: &mut Hard) {
    unsafe {
        let n = GetSystemFirmwareTable(FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB")), 0, None) as usize;
        let mut b = vec![0u8; n];
        if n < 8 || GetSystemFirmwareTable(FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB")), 0, Some(&mut b)) as usize != n {
            return;
        }
        let mut t = &b[8..];
        while t.len() > 4 && t[1] as usize >= 4 && t.len() >= t[1] as usize {
            let (kind, len) = (t[0], t[1] as usize);
            if kind == 17 && len > 0x15 {
                h.ram_slots += 1;
                let w = |o: usize| if o + 1 < len { u16::from_le_bytes([t[o], t[o + 1]]) } else { 0 };
                if w(0x0C) != 0 {
                    h.ram_used += 1;
                    let set = w(0x20);
                    h.ram_mhz = h.ram_mhz.max(if set != 0 { set } else { w(0x15) } as u32);
                    h.ram_kind = match t[0x12] {
                        24 => "DDR3",
                        26 => "DDR4",
                        30 => "LPDDR4",
                        34 => "DDR5",
                        35 => "LPDDR5",
                        _ => "",
                    };
                }
            }
            // strings follow, closed by two zeros
            let mut e = len;
            while e + 1 < t.len() && (t[e] != 0 || t[e + 1] != 0) {
                e += 1;
            }
            if e + 2 > t.len() {
                break;
            }
            t = &t[e + 2..];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(pid: u32, parent: u32, name: &str, path: &str) -> Proc {
        Proc { parent, born: pid as i64, cpu: 1.0, mem: 10, ..blank(pid, name, path) }
    }
    #[test]
    fn helpers_join_their_program() {
        let mut s = Snap {
            procs: vec![
                p(10, 1, "explorer.exe", "C:\\Windows\\explorer.exe"),
                p(20, 10, "app.exe", "C:\\Program Files\\App\\app.exe"),
                p(21, 20, "helper.exe", "C:\\Program Files\\App\\bin\\helper.exe"),
                p(22, 20, "msedgewebview2.exe", "C:\\Program Files (x86)\\Microsoft\\EdgeWebView\\x.exe"),
                p(30, 10, "other.exe", "C:\\Tools\\Other\\other.exe"),
                p(31, 10, "app.exe", "C:\\Program Files\\App\\app.exe"),
            ],
            ..Default::default()
        };
        group(&mut s);
        let g = s.group("c:\\program files\\app\\app.exe").unwrap();
        assert_eq!(g.procs.len(), 4);
        assert_eq!(g.mem, 40);
        assert_eq!(s.groups.len(), 3);
    }
    /// A parent that ended may have had its number handed to a newer process.
    #[test]
    fn a_younger_parent_is_no_parent() {
        let mut s = Snap { procs: vec![p(20, 50, "a.exe", "C:\\X\\Y\\a.exe"), p(50, 1, "b.exe", "C:\\X\\Y\\b.exe")], ..Default::default() };
        group(&mut s);
        assert_eq!(s.groups.len(), 2);
    }
    #[test]
    fn reads_this_pc() {
        let s = start(250, true, false, |_, _| {});
        std::thread::sleep(Duration::from_millis(2500));
        let n = s.snap.lock().unwrap().clone();
        let me = n.procs.iter().find(|p| p.pid == std::process::id()).expect("finds itself");
        assert!(me.path.to_lowercase().ends_with(".exe") && me.mem > 100_000 && me.threads > 1 && !me.own.cmd.is_empty());
        assert!(n.mem.total > 1 << 30 && n.mem.free < n.mem.total);
        assert_eq!(n.cores.len(), s.hard.threads);
        assert!(!n.disks.is_empty() && n.procs.len() > 20 && n.groups.len() > 5);
        let sum: f32 = n.procs.iter().map(|p| p.cpu).sum();
        assert!(sum <= 110.0, "shares add up to {sum}");
        let mut top = n.groups.clone();
        top.sort_by(|a, b| b.mem.cmp(&a.mem));
        eprintln!("cost {:.1} ms, cpu {:.1}, sum {sum:.1}, {:.0} MHz, {:?}", n.cost, n.cpu, n.mhz, s.hard);
        eprintln!("{:?}\n{:?}\n{:?}", n.disks, n.nets.iter().map(|n| (n.down, n.up, n.speed)).collect::<Vec<_>>(), n.gpus);
        for g in top.iter().take(14) {
            eprintln!("{:?} {} x{} {} {:.1}% gpu {:.1}", g.kind, g.name, g.procs.len(), know::bytes(g.mem), g.cpu, g.gpu);
        }
    }
}
