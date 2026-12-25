//! A made-up PC, for pictures that show nobody's own programs. PULSE_DEMO=1 turns it on.
use crate::act::{From, Link, Person, Pile, Service, Starter};
use crate::probe::{Disk, Gpu, Hard, Info, Mem, Net, Own, Proc, Snap, blank};
use std::sync::Arc;

pub fn hard() -> Hard {
    Hard { cpu: "8-Core Processor".into(), cores: 8, threads: 16, base_mhz: 3800, l2: 8 << 20, l3: 32 << 20, virt: true, ram_mhz: 6000, ram_kind: "DDR5", ram_used: 2, ram_slots: 4, installed: 32 << 30 }
}
/// name, folder, title, maker, window, processes, processor, MB, disk MB/s, network MB/s, graphics
type Fake = (&'static str, &'static str, &'static str, &'static str, &'static str, u32, f32, u64, f64, f64, f32);
const APPS: &[Fake] = &[
    ("msedge.exe", "C:\\Program Files (x86)\\Microsoft\\Edge\\Application", "Microsoft Edge", "Microsoft Corporation", "Weather - Edge", 14, 6.4, 1840, 0.6, 2.8, 4.0),
    ("Meadow.exe", "C:\\Program Files\\Meadow", "Meadow", "Example Games", "Meadow", 2, 21.0, 4210, 3.4, 0.2, 61.0),
    ("Atelier.exe", "C:\\Program Files\\Atelier", "Atelier Paint", "Example Software", "Harbour at dawn.atl", 3, 3.1, 1260, 0.0, 0.0, 2.2),
    ("notepad.exe", "C:\\Windows\\System32", "Notepad", "Microsoft Corporation", "Shopping list", 1, 0.0, 38, 0.0, 0.0, 0.0),
    ("reel.exe", "C:\\Users\\Alex\\AppData\\Local\\Programs\\Reel", "Reel", "", "Reel", 1, 1.2, 236, 1.1, 0.0, 3.0),
    ("stow.exe", "C:\\Users\\Alex\\AppData\\Local\\Programs\\Stow", "Stow", "", "Documents", 1, 0.2, 148, 0.0, 0.0, 0.3),
    ("Courier.exe", "C:\\Program Files\\Courier", "Courier Chat", "Example Software", "", 5, 0.8, 612, 0.0, 0.1, 0.0),
    ("BackupBuddy.exe", "C:\\Program Files\\BackupBuddy", "Backup Buddy", "Example Software", "", 2, 9.6, 320, 48.0, 6.1, 0.0),
    ("cut.exe", "C:\\Program Files\\Cut", "Cut", "", "", 1, 0.0, 31, 0.0, 0.0, 0.0),
    ("pulse.exe", "C:\\Program Files\\Pulse", "Pulse", "", "", 1, 0.4, 96, 0.0, 0.0, 0.4),
    ("LampLight.exe", "C:\\Program Files\\LampLight", "LampLight", "Example Lighting", "", 3, 0.6, 210, 0.0, 0.0, 0.0),
    ("explorer.exe", "C:\\Windows", "Windows Explorer", "Microsoft Corporation", "", 1, 0.5, 182, 0.0, 0.0, 0.2),
    ("dwm.exe", "C:\\Windows\\System32", "Desktop Window Manager", "Microsoft Corporation", "", 1, 1.3, 124, 0.0, 0.0, 5.2),
    ("svchost.exe", "C:\\Windows\\System32", "Host Process", "Microsoft Corporation", "", 22, 0.7, 540, 0.3, 0.1, 0.0),
    ("MsMpEng.exe", "C:\\ProgramData\\Microsoft\\Windows Defender", "Antimalware Service", "Microsoft Corporation", "", 1, 1.8, 264, 2.0, 0.0, 0.0),
    ("audiodg.exe", "C:\\Windows\\System32", "Audio Device Graph", "Microsoft Corporation", "", 1, 0.3, 22, 0.0, 0.0, 0.0),
    ("SearchIndexer.exe", "C:\\Windows\\System32", "Search Indexer", "Microsoft Corporation", "", 1, 0.1, 58, 0.2, 0.0, 0.0),
    ("lsass.exe", "C:\\Windows\\System32", "Local Security Authority", "Microsoft Corporation", "", 1, 0.0, 19, 0.0, 0.0, 0.0),
];
const SERVICES: [&str; 6] = ["Windows Update", "Windows Audio", "DHCP Client", "Print Spooler", "Task Scheduler", "Network List Service"];

/// When this copy of Pulse began, so ages stay put.
fn start() -> i64 {
    static T: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *T.get_or_init(crate::trail::now)
}
/// A smooth wander between 0 and 1 that never looks like a sine.
fn wander(t: f64, seed: f64) -> f64 {
    let v = (t * 0.11 + seed).sin() + 0.6 * (t * 0.29 + seed * 2.3).sin() + 0.35 * (t * 0.83 + seed * 4.1).sin() + 0.2 * (t * 1.9 + seed * 7.7).sin();
    (v / 4.3 + 0.5).clamp(0.0, 1.0)
}
/// The PC at second `t`. Around t = 1500 and t = 2900 the backup is hard at work.
pub fn snap(n: u64, t: f64) -> Snap {
    let rush = |at: f64, w: f64| (-((t - at) / w).powi(2)).exp();
    let heavy = (rush(1500.0, 130.0) + 0.8 * rush(2900.0, 80.0)).min(1.0);
    let mut s = Snap { n, up: 2 * 86400 + 5 * 3600 + t as u64, cost: 4.0, net_each: true, ..Default::default() };
    let mut pid = 1200;
    for (i, f) in APPS.iter().enumerate() {
        let k = wander(t, i as f64 * 1.7) * 1.3 + 0.35;
        let k = if f.0 == "BackupBuddy.exe" { 0.15 + 5.5 * heavy } else { k };
        for j in 0..f.5 {
            // the first does most of it
            let part = if f.5 == 1 { 1.0 } else if j == 0 { 0.5 } else { 0.5 / (f.5 - 1) as f64 };
            pid += 4 + (i as u32 * 12 + j * 8) % 60;
            let mut p: Proc = blank(pid, f.0, &format!("{}\\{}", f.1, f.0));
            // real icons where this PC has them
            p.parent = if j > 0 { pid - (4 + (i as u32 * 12 + j * 8) % 60) } else { 900 };
            p.born = (start() - 7200 - 1900 * (i as i64 % 7) + 11_644_473_600) * 10_000_000 + pid as i64;
            p.info = Arc::new(Info { desc: f.2.into(), company: f.3.into(), version: "1.0".into() });
            p.own = Arc::new(Own { user: if i > 10 { "SYSTEM".into() } else { "Alex".into() }, cmd: format!("\"{}\\{}\"", f.1, f.0), admin: false, bits32: false });
            p.cpu = (f.6 as f64 * k * part) as f32;
            p.cpu_time = (f.6 as f64 * part * (3000.0 + t) * 16.0 / 100.0 * 1e7) as i64;
            p.mem = ((f.7 << 20) as f64 * part * (0.97 + 0.06 * wander(t * 0.3, i as f64))) as u64;
            (p.working, p.commit) = (p.mem * 5 / 4, p.mem * 6 / 5);
            p.read = f.8 * 0.4 * 1e6 * k * part;
            p.write = f.8 * 0.6 * 1e6 * k * part;
            p.net = f.9 * 1e6 * k * part;
            p.gpu = if j == 0 { (f.10 as f64 * k).min(95.0) as f32 } else { 0.0 };
            p.vram = ((f.10 * 40.0) as u64) << 20;
            (p.threads, p.handles) = (6 + (pid % 40), 180 + pid % 900);
            p.eco = f.0 == "SearchIndexer.exe";
            if j == 0 && !f.4.is_empty() {
                p.windows = vec![(1, f.4.into())];
            }
            if f.0 == "svchost.exe" {
                p.services = vec![SERVICES[j as usize % 6].into()];
            }
            s.procs.push(p);
        }
    }
    s.cpu = s.procs.iter().map(|p| p.cpu).sum::<f32>().min(99.0);
    s.kernel = s.cpu * 0.2;
    s.cores = (0..16).map(|i| (s.cpu as f64 * (0.45 + 1.1 * wander(t * 1.6, i as f64 * 3.1))).clamp(0.0, 100.0) as f32).collect();
    s.mhz = 4100.0 + 700.0 * wander(t, 9.0) as f32;
    let total = 32u64 << 30;
    let used = s.procs.iter().map(|p| p.mem).sum::<u64>() + (3u64 << 30);
    s.mem = Mem { total, free: total - used, cached: 9 << 30, commit: used * 5 / 4, commit_limit: 40 << 30, paged: 612 << 20, nonpaged: 418 << 20, squeezed: 340 << 20 };
    s.disks = vec![Disk { name: "0 C:".into(), model: "SSD".into(), busy: (4.0 + 12.0 * wander(t, 5.0) + 70.0 * heavy) as f32, read: 6e6 * wander(t, 6.0) + 9e7 * heavy, write: 4e6 * wander(t, 8.0) + 1.4e8 * heavy, wait_ms: 0.4 + 2.0 * heavy, total: 1000 << 30, free: 412 << 30 }];
    s.nets = vec![Net { name: "Wi-Fi".into(), card: "Wireless network card".into(), wifi: true, down: 2.4e6 * wander(t, 2.0) + 3e5, up: 3e5 * wander(t, 3.0) + 4e6 * heavy, speed: 1_200_000_000, got: 9_400_000_000 + (t * 1e6) as u64, sent: 1_200_000_000 }];
    let g = s.procs.iter().map(|p| p.gpu).sum::<f32>().min(97.0);
    s.gpus = vec![Gpu { name: "Graphics card, 12 GB".into(), busy: g, engines: vec![("3D".into(), g), ("Copy".into(), 1.0), ("VideoDecode".into(), 3.0), ("VideoEncode".into(), 0.0)], vram: 5 << 30, vram_total: 12 << 30, shared: 300 << 20, temp: 58 + (g / 12.0) as u32, watts: 60.0 + g, fan: 34, clock: 2310, driver: "600.10".into() }];
    s.threads = s.procs.iter().map(|p| p.threads).sum();
    s.handles = s.procs.iter().map(|p| p.handles).sum();
    crate::probe::group(&mut s);
    s
}
pub fn starters() -> Vec<Starter> {
    let v = [
        ("Courier Chat", "Example Software", "C:\\Program Files\\Courier\\Courier.exe", true),
        ("Cut", "", "C:\\Program Files\\Cut\\cut.exe", true),
        ("LampLight", "Example Lighting", "C:\\Program Files\\LampLight\\LampLight.exe", true),
        ("Pulse", "", "C:\\Program Files\\Pulse\\pulse.exe", true),
        ("Stow", "", "C:\\Users\\Alex\\AppData\\Local\\Programs\\Stow\\stow.exe", true),
        ("Backup Buddy", "Example Software", "C:\\Program Files\\BackupBuddy\\BackupBuddy.exe", true),
        ("Microsoft Edge", "Microsoft Corporation", "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe", false),
        ("Meadow Launcher", "Example Games", "C:\\Program Files\\Meadow\\Launcher.exe", false),
        ("Phone Link", "Microsoft Corporation", "", false),
    ];
    v.into_iter().map(|(t, c, p, on)| Starter { name: t.into(), title: t.into(), company: c.into(), cmd: format!("\"{p}\""), path: p.into(), on, from: From::Run { all: false, old: false }, missing: false }).collect()
}
pub fn services() -> Vec<Service> {
    let v: [(&str, &str, &str, bool, u32); 14] = [
        ("Backup Buddy Service", "BackupBuddySvc", "Copies your files at night.", true, 2),
        ("Bluetooth Support Service", "bthserv", "Finds and talks to Bluetooth devices.", true, 3),
        ("DHCP Client", "Dhcp", "Gets this PC an address on the network.", true, 2),
        ("DNS Client", "Dnscache", "Remembers where names on the internet lead.", true, 2),
        ("Downloaded Maps Manager", "MapsBroker", "Gives apps the maps you downloaded.", false, 2),
        ("Fax", "Fax", "Sends and receives faxes.", false, 3),
        ("LampLight Service", "LampLightSvc", "", true, 2),
        ("Network List Service", "netprofm", "Knows which networks this PC joined.", true, 3),
        ("Print Spooler", "Spooler", "Hands documents to the printer.", true, 2),
        ("Remote Registry", "RemoteRegistry", "Lets others change the registry of this PC.", false, 4),
        ("Task Scheduler", "Schedule", "Starts things at their time.", true, 2),
        ("Windows Audio", "Audiosrv", "Plays sound.", true, 2),
        ("Windows Search", "WSearch", "Keeps the index for quick searching.", true, 2),
        ("Windows Update", "wuauserv", "Finds and installs updates.", false, 3),
    ];
    v.into_iter().enumerate().map(|(i, (t, n, a, on, start))| Service { name: n.into(), title: t.into(), about: a.into(), pid: if on { 2300 + i as u32 * 212 } else { 0 }, running: on, busy: false, start, late: n == "WSearch", path: format!("C:\\Windows\\System32\\{n}.exe"), stoppable: on }).collect()
}
pub fn people() -> Vec<Person> {
    vec![Person { session: 1, name: "Alex".into(), state: "Signed in", me: true }]
}
pub fn links() -> Vec<Link> {
    let s = snap(9, 100.0);
    let pid = |n: &str| s.procs.iter().find(|p| &*p.name == n).map_or(0, |p| p.pid);
    let l = |n: &str, port: u16, far: &str, far_port: u16, state: &'static str| Link { pid: pid(n), tcp: true, local: if far.is_empty() { "127.0.0.1".into() } else { "192.0.2.10".into() }, port, far: far.into(), far_port, state };
    vec![
        l("msedge.exe", 51422, "198.51.100.24", 443, "Connected"),
        l("msedge.exe", 51430, "203.0.113.8", 443, "Connected"),
        l("Courier.exe", 51501, "198.51.100.77", 443, "Connected"),
        l("BackupBuddy.exe", 51618, "203.0.113.90", 443, "Connected"),
        l("Meadow.exe", 50212, "198.51.100.5", 7777, "Connected"),
        l("LampLight.exe", 8123, "", 0, "Listening"),
        l("svchost.exe", 135, "", 0, "Listening"),
    ]
}
pub fn pile(p: &mut Pile, i: usize) {
    std::thread::sleep(std::time::Duration::from_millis(60));
    p.size = [2_410, 780, 96, 1_320, 240, 610, 12, 88, 1_050][i % 9] << 20;
    p.files = 400;
}
