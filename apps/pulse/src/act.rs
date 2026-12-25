//! Everything that changes something: ending, pausing, priorities, services, startup, connections, cleaning up.
use crate::know::{self, Safe};
use crate::probe::Proc;
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use windows::Win32::Foundation::*;
use windows::Win32::System::Services::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR};

windows_core::link!("ntdll.dll" "system" fn NtSuspendProcess(h: HANDLE) -> i32);
windows_core::link!("ntdll.dll" "system" fn NtResumeProcess(h: HANDLE) -> i32);

#[cfg(test)]
const QUIET: u32 = 0x0800_0000;
pub type Did = Result<(), String>;

fn say(e: windows::core::Error) -> String {
    match e.code().0 as u32 {
        0x8007_0005 => "Needs administrator rights".into(),
        0x8007_0057 => "It has already ended".into(),
        _ => e.message().trim().to_string(),
    }
}
/// A process, checked to be the one that was meant: numbers are used again.
struct Hold(HANDLE);
impl Hold {
    fn open(pid: u32, born: i64, want: PROCESS_ACCESS_RIGHTS) -> Result<Hold, String> {
        unsafe {
            let h = Hold(OpenProcess(want | PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(say)?);
            let mut t = [FILETIME::default(); 4];
            let [a, b, c, d] = &mut t;
            GetProcessTimes(h.0, a, b, c, d).map_err(say)?;
            if born != 0 && (t[0].dwHighDateTime as i64) << 32 | t[0].dwLowDateTime as i64 != born {
                return Err("It has already ended".into());
            }
            Ok(h)
        }
    }
}
impl Drop for Hold {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

// ------------------------------------------------------------ processes

pub fn end(p: &Proc) -> Did {
    if know::safe(&p.name, &p.path) == Safe::Never {
        return Err("Windows cannot run without it".into());
    }
    let h = Hold::open(p.pid, p.born, PROCESS_TERMINATE)?;
    unsafe {
        let mut c = windows::core::BOOL(0);
        // ending one of these is a blue screen
        if IsProcessCritical(h.0, &mut c).is_ok() && c.as_bool() {
            return Err("Windows cannot run without it".into());
        }
        TerminateProcess(h.0, 1).map_err(say)
    }
}
/// Asks its windows to close, so it can offer to save.
pub fn close(p: &Proc) {
    for (h, _) in &p.windows {
        let _ = unsafe { PostMessageW(Some(HWND(*h as _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}
pub fn pause(p: &Proc, on: bool) -> Did {
    let s = know::safe(&p.name, &p.path);
    if on && matches!(s, Safe::Never | Safe::Care) {
        return Err("Windows needs it".into());
    }
    let h = Hold::open(p.pid, p.born, PROCESS_SUSPEND_RESUME)?;
    let r = unsafe { if on { NtSuspendProcess(h.0) } else { NtResumeProcess(h.0) } };
    if r < 0 { Err("Windows would not allow it".into()) } else { Ok(()) }
}
pub const PRIORITIES: [(&str, u32, i32); 6] = [("Real time", 0x100, 24), ("High", 0x80, 13), ("Above normal", 0x8000, 10), ("Normal", 0x20, 8), ("Below normal", 0x4000, 6), ("Low", 0x40, 4)];
pub fn priority_name(base: i32) -> &'static str {
    match base {
        24.. => "Real time",
        11..=23 => "High",
        9..=10 => "Above normal",
        7..=8 => "Normal",
        5..=6 => "Below normal",
        _ => "Low",
    }
}
pub fn priority(p: &Proc, class: u32) -> Did {
    let h = Hold::open(p.pid, p.born, PROCESS_SET_INFORMATION)?;
    unsafe { SetPriorityClass(h.0, PROCESS_CREATION_FLAGS(class)).map_err(say) }
}
/// Efficiency mode: slow, cool cores and the back of the queue.
pub fn eco(p: &Proc, on: bool) -> Did {
    let h = Hold::open(p.pid, p.born, PROCESS_SET_INFORMATION)?;
    unsafe {
        let s = PROCESS_POWER_THROTTLING_STATE { Version: 1, ControlMask: on as u32, StateMask: on as u32 };
        SetProcessInformation(h.0, ProcessPowerThrottling, &s as *const _ as _, size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32).map_err(say)?;
        SetPriorityClass(h.0, if on { IDLE_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS }).map_err(say)
    }
}
/// Which cores it may use, and which there are.
pub fn affinity(p: &Proc) -> Option<(usize, usize)> {
    let h = Hold::open(p.pid, p.born, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
    let (mut a, mut b) = (0, 0);
    unsafe { GetProcessAffinityMask(h.0, &mut a, &mut b).ok()? };
    Some((a, b))
}
pub fn set_affinity(p: &Proc, mask: usize) -> Did {
    let h = Hold::open(p.pid, p.born, PROCESS_SET_INFORMATION)?;
    unsafe { SetProcessAffinityMask(h.0, mask).map_err(say) }
}
/// Hands back memory it is not using right now.
pub fn trim(p: &Proc) -> Did {
    let h = Hold::open(p.pid, p.born, PROCESS_SET_QUOTA)?;
    unsafe { windows::Win32::System::ProcessStatus::EmptyWorkingSet(h.0).map_err(say) }
}
/// Everything in its memory, for whoever has to find out why it broke.
pub fn dump(p: &Proc) -> Result<PathBuf, String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::System::Diagnostics::Debug::*;
    let h = Hold::open(p.pid, p.born, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_DUP_HANDLE)?;
    let dir = crate::system::data_dir().join("Dumps");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let to = dir.join(format!("{} {}.dmp", know::stem(&p.name), p.pid));
    let f = std::fs::File::create(&to).map_err(|e| e.to_string())?;
    let kind = MiniDumpWithFullMemory | MiniDumpWithHandleData | MiniDumpWithThreadInfo | MiniDumpWithUnloadedModules;
    unsafe { MiniDumpWriteDump(h.0, p.pid, HANDLE(f.as_raw_handle()), kind, None, None, None).map_err(say)? };
    Ok(to)
}
/// Starts it again the way it was started.
pub fn restart(p: &Proc) -> Did {
    if p.path.is_empty() {
        return Err("Nobody knows where it came from".into());
    }
    let (path, args) = (p.path.to_string(), arguments(&p.own.cmd).to_string());
    end(p)?;
    std::thread::sleep(Duration::from_millis(500));
    if crate::system::elevated() && !p.own.admin {
        return crate::system::plainly(Path::new(&path), &args);
    }
    std::process::Command::new(&path).raw_arg(args).current_dir(Path::new(&path).parent().unwrap_or(Path::new("C:\\"))).spawn().map(|_| ()).map_err(|e| e.to_string())
}
/// A command line without the program itself.
pub fn arguments(cmd: &str) -> &str {
    let c = cmd.trim_start();
    match c.strip_prefix('"') {
        Some(r) => r.split_once('"').map_or("", |r| r.1).trim_start(),
        None => c.split_once(' ').map_or("", |r| r.1).trim_start(),
    }
}
pub fn show(p: &Proc) -> bool {
    let Some((h, _)) = p.windows.first() else { return false };
    crate::system::to_front(*h);
    true
}

/// "notepad", "C:\x.txt", "shell:startup", "https://…": what the Run box takes.
pub fn run(line: &str, admin: bool) -> Did {
    use windows::Win32::UI::Shell::ShellExecuteW;
    let line = expand(line.trim());
    if line.is_empty() {
        return Ok(());
    }
    let (file, args) = if Path::new(&line).exists() {
        (line.clone(), String::new())
    } else if let Some(r) = line.strip_prefix('"') {
        r.split_once('"').map(|(a, b)| (a.to_string(), b.trim().to_string())).unwrap_or((r.to_string(), String::new()))
    } else {
        // the longest beginning that is a file, so paths with spaces work without quotes
        let cut = line.match_indices(' ').map(|m| m.0).filter(|i| Path::new(&line[..*i]).is_file()).last().or_else(|| line.find(' ').filter(|_| !line.contains("://")));
        cut.map_or((line.clone(), String::new()), |i| (line[..i].to_string(), line[i + 1..].to_string()))
    };
    if !admin && crate::system::elevated() {
        // what somebody starts from here gets their own rights, not ours
        return crate::system::plainly(&crate::system::exe(), &format!("--run {line}"));
    }
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let r = unsafe { ShellExecuteW(None, &HSTRING::from(if admin { "runas" } else { "open" }), &HSTRING::from(&file), &HSTRING::from(args), &HSTRING::from(home), SW_SHOWNORMAL) };
    match r.0 as usize {
        0..=32 if unsafe { GetLastError() } == ERROR_CANCELLED => Ok(()),
        2 | 3 => Err(format!("Windows cannot find \u{201c}{file}\u{201d}")),
        0..=32 => Err(format!("\u{201c}{file}\u{201d} would not start")),
        _ => Ok(()),
    }
}
fn expand(s: &str) -> String {
    let mut o = s.to_string();
    while let Some(a) = o.find('%') {
        let Some(b) = o[a + 1..].find('%').map(|b| a + 1 + b) else { break };
        let Ok(v) = std::env::var(&o[a + 1..b]) else { break };
        o.replace_range(a..=b, &v);
    }
    o
}

// ------------------------------------------------------------ services

#[derive(Clone, Debug, Default)]
pub struct Service {
    pub name: String,
    pub title: String,
    pub about: String,
    pub pid: u32,
    pub running: bool,
    pub busy: bool,
    /// 2 with Windows, 3 when needed, 4 off
    pub start: u32,
    pub late: bool,
    pub path: String,
    pub stoppable: bool,
}
struct Sc(SC_HANDLE);
impl Drop for Sc {
    fn drop(&mut self) {
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}
/// Names, state and process of every service; quick.
pub fn services_raw() -> Vec<Service> {
    unsafe {
        let Ok(m) = OpenSCManagerW(None, None, SC_MANAGER_ENUMERATE_SERVICE).map(Sc) else { return vec![] };
        // Windows refuses more than 256 KB at a time
        let mut b = vec![0u64; 30 * 1024];
        let (mut need, mut n, mut at) = (0, 0, 0);
        let mut out = vec![];
        loop {
            let s = std::slice::from_raw_parts_mut(b.as_mut_ptr() as *mut u8, b.len() * 8);
            let r = EnumServicesStatusExW(m.0, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, Some(s), &mut need, &mut n, Some(&mut at), None);
            let more = r.as_ref().is_err_and(|e| e.code() == ERROR_MORE_DATA.to_hresult());
            if r.is_err() && !more {
                return out;
            }
            for e in std::slice::from_raw_parts(b.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, n as usize) {
                let s = &e.ServiceStatusProcess;
                out.push(Service {
                    name: e.lpServiceName.to_string().unwrap_or_default(),
                    title: e.lpDisplayName.to_string().unwrap_or_default(),
                    pid: s.dwProcessId,
                    running: s.dwCurrentState == SERVICE_RUNNING,
                    busy: matches!(s.dwCurrentState, SERVICE_START_PENDING | SERVICE_STOP_PENDING),
                    stoppable: s.dwControlsAccepted & SERVICE_ACCEPT_STOP != 0,
                    ..Default::default()
                });
            }
            if !more || n == 0 {
                return out;
            }
        }
    }
}
/// With what each is for and how it starts.
pub fn services() -> Vec<Service> {
    let mut v = services_raw();
    unsafe {
        let Ok(m) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).map(Sc) else { return v };
        let mut b = vec![0u64; 1024];
        for s in &mut v {
            let Ok(h) = OpenServiceW(m.0, &HSTRING::from(&s.name), SERVICE_QUERY_CONFIG).map(Sc) else { continue };
            let mut need = 0;
            if QueryServiceConfigW(h.0, Some(b.as_mut_ptr() as _), 8192, &mut need).is_ok() {
                let c = &*(b.as_ptr() as *const QUERY_SERVICE_CONFIGW);
                s.start = c.dwStartType.0;
                s.path = c.lpBinaryPathName.to_string().unwrap_or_default();
            }
            let bytes = std::slice::from_raw_parts_mut(b.as_mut_ptr() as *mut u8, 8192);
            if QueryServiceConfig2W(h.0, SERVICE_CONFIG_DESCRIPTION, Some(bytes), &mut need).is_ok() {
                let d = &*(b.as_ptr() as *const SERVICE_DESCRIPTIONW);
                if !d.lpDescription.is_null() {
                    s.about = d.lpDescription.to_string().unwrap_or_default();
                }
            }
            let bytes = std::slice::from_raw_parts_mut(b.as_mut_ptr() as *mut u8, 8192);
            if QueryServiceConfig2W(h.0, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, Some(bytes), &mut need).is_ok() {
                s.late = b[0] as u32 & 1 != 0;
            }
        }
    }
    v.sort_by_key(|s| s.title.to_lowercase());
    v
}
/// "start", "stop", "restart", or "auto", "manual", "off" for how it starts.
pub fn service(name: &str, what: &str) -> Did {
    unsafe {
        let m = Sc(OpenSCManagerW(None, None, SC_MANAGER_CONNECT).map_err(say)?);
        let want = match what {
            "auto" | "manual" | "off" => SERVICE_CHANGE_CONFIG,
            _ => SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS,
        };
        let h = Sc(OpenServiceW(m.0, &HSTRING::from(name), want).map_err(say)?);
        if want == SERVICE_CHANGE_CONFIG {
            let k = match what {
                "auto" => SERVICE_AUTO_START,
                "manual" => SERVICE_DEMAND_START,
                _ => SERVICE_DISABLED,
            };
            return ChangeServiceConfigW(h.0, ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE), k, SERVICE_ERROR(SERVICE_NO_CHANGE), None, None, None, None, None, None, None).map_err(say);
        }
        let mut s = SERVICE_STATUS::default();
        if what != "start" {
            ControlService(h.0, SERVICE_CONTROL_STOP, &mut s).map_err(say)?;
            for _ in 0..100 {
                if QueryServiceStatus(h.0, &mut s).is_err() || s.dwCurrentState == SERVICE_STOPPED {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if s.dwCurrentState != SERVICE_STOPPED {
                return Err("It is taking long to stop".into());
            }
        }
        if what != "stop" { StartServiceW(h.0, None).map_err(say) } else { Ok(()) }
    }
}

// ------------------------------------------------------------ what starts with Windows

#[derive(Clone, Debug, PartialEq)]
pub enum From {
    /// registry, for everybody or not, and whether it is the list of 32-bit programs
    Run { all: bool, old: bool },
    Folder { all: bool },
    Store { key: String },
}
#[derive(Clone, Debug)]
pub struct Starter {
    pub name: String,
    pub title: String,
    pub company: String,
    pub cmd: String,
    pub path: String,
    pub on: bool,
    pub from: From,
    pub missing: bool,
}
impl Starter {
    pub fn everybody(&self) -> bool {
        matches!(self.from, From::Run { all: true, .. } | From::Folder { all: true })
    }
}
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_OLD: &str = "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run";
const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved";
const STORE: &str = "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\SystemAppData";

fn root(all: bool) -> winreg::RegKey {
    use winreg::enums::*;
    winreg::RegKey::predef(if all { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER })
}
fn startup_dir(all: bool) -> PathBuf {
    PathBuf::from(std::env::var_os(if all { "ProgramData" } else { "APPDATA" }).unwrap_or_default()).join("Microsoft\\Windows\\Start Menu\\Programs\\Startup")
}
fn approved(f: &From) -> Option<(winreg::RegKey, String)> {
    let (all, sub) = match f {
        From::Run { all, old } => (*all, if *old { "Run32" } else { "Run" }),
        From::Folder { all } => (*all, "StartupFolder"),
        From::Store { .. } => return None,
    };
    Some((root(all), format!("{APPROVED}\\{sub}")))
}
/// The program a command starts.
pub fn program(cmd: &str) -> String {
    let c = expand(cmd.trim());
    if let Some(r) = c.strip_prefix('"') {
        return r.split('"').next().unwrap_or("").to_string();
    }
    let low = c.to_lowercase();
    for e in [".exe", ".bat", ".cmd", ".vbs", ".lnk"] {
        if let Some(i) = low.find(e) {
            return c[..i + e.len()].to_string();
        }
    }
    c.split(' ').next().unwrap_or("").to_string()
}
pub fn starters() -> Vec<Starter> {
    let mut v = vec![];
    let mut add = |name: String, cmd: String, path: String, from: From| {
        let on = approved(&from).and_then(|(r, k)| r.open_subkey(k).ok()?.get_raw_value(&name).ok()).is_none_or(|b| b.bytes.first().is_none_or(|x| x & 1 == 0));
        let i = crate::system::about(&path);
        let missing = !path.is_empty() && Path::new(&path).is_absolute() && !Path::new(&path).exists();
        let title = if i.0.is_empty() || path.to_lowercase().starts_with("c:\\windows\\") { name.trim_end_matches(".lnk").to_string() } else { i.0 };
        v.push(Starter { title, company: i.1, name, cmd, path, on, from, missing });
    };
    for (all, old, k) in [(false, false, RUN), (true, false, RUN), (true, true, RUN_OLD)] {
        if let Ok(k) = root(all).open_subkey(k) {
            for (n, x) in k.enum_values().flatten() {
                use winreg::types::FromRegValue;
                let c = String::from_reg_value(&x).unwrap_or_default();
                if !c.is_empty() {
                    let p = program(&c);
                    add(n, c, p, From::Run { all, old });
                }
            }
        }
    }
    for all in [false, true] {
        for e in std::fs::read_dir(startup_dir(all)).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let p = e.path();
            let t = if n.to_lowercase().ends_with(".lnk") { crate::system::link_target(&p).unwrap_or_default() } else { p.to_string_lossy().into_owned() };
            add(n, p.to_string_lossy().into_owned(), t, From::Folder { all });
        }
    }
    // store apps keep a switch each
    if let Ok(k) = root(false).open_subkey(STORE) {
        for pack in k.enum_keys().flatten() {
            let Ok(p) = k.open_subkey(&pack) else { continue };
            for t in p.enum_keys().flatten() {
                let Ok(s) = p.open_subkey(&t).and_then(|t| t.get_value::<u32, _>("State")) else { continue };
                let title = pack.split('_').next().unwrap_or(&pack);
                let title = title.split_once('.').map_or(title, |t| t.1);
                v.push(Starter { name: t.clone(), title: spaced(title), company: pack.split('.').next().unwrap_or("").to_string(), cmd: String::new(), path: String::new(), on: s == 2 || s == 4, from: From::Store { key: format!("{STORE}\\{pack}\\{t}") }, missing: false });
            }
        }
    }
    v.sort_by_key(|s| (!s.on, s.title.to_lowercase()));
    v
}
/// "WindowsTerminal" reads better as "Windows Terminal".
fn spaced(s: &str) -> String {
    let mut o = String::new();
    let mut was = false;
    for c in s.chars() {
        if c.is_uppercase() && was {
            o.push(' ');
        }
        was = c.is_lowercase();
        o.push(if c == '.' { ' ' } else { c });
    }
    o
}
/// The same switch Windows' own Task Manager flips, so both always agree. Nothing is deleted.
pub fn starter(s: &Starter, on: bool) -> Did {
    use winreg::enums::*;
    let bad = |e: std::io::Error| if e.kind() == std::io::ErrorKind::PermissionDenied { "Needs administrator rights".to_string() } else { e.to_string() };
    if let From::Store { key } = &s.from {
        let k = root(false).open_subkey_with_flags(key, KEY_SET_VALUE).map_err(bad)?;
        k.set_value("State", &(if on { 2u32 } else { 1 })).map_err(bad)?;
        return k.set_value("UserEnabledStartupOnce", &1u32).map_err(bad);
    }
    let (r, k) = approved(&s.from).unwrap();
    let mut b = vec![if on { 2u8 } else { 3 }, 0, 0, 0];
    // when it was switched off, as Windows notes it
    let t = if on { 0 } else { SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64 / 100 + 116_444_736_000_000_000) };
    b.extend(t.to_le_bytes());
    r.create_subkey(k).map_err(bad)?.0.set_raw_value(&s.name, &winreg::RegValue { vtype: REG_BINARY, bytes: b.into() }).map_err(bad)
}

// ------------------------------------------------------------ people signed in

#[derive(Clone, Debug, Default)]
pub struct Person {
    pub session: u32,
    pub name: String,
    pub state: &'static str,
    pub me: bool,
}
pub fn people() -> Vec<Person> {
    use windows::Win32::System::RemoteDesktop::*;
    unsafe {
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        if WTSEnumerateSessionsW(None, 0, 1, &mut p, &mut n).is_err() {
            return vec![];
        }
        let mut me = 0;
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut me);
        let v = std::slice::from_raw_parts(p, n as usize)
            .iter()
            .filter_map(|s| {
                let (mut b, mut l) = (PWSTR::null(), 0);
                WTSQuerySessionInformationW(None, s.SessionId, WTSUserName, &mut b, &mut l).ok()?;
                let name = b.to_string().unwrap_or_default();
                WTSFreeMemory(b.0 as _);
                (!name.is_empty()).then(|| Person { session: s.SessionId, name, state: if s.State == WTSActive { "Signed in" } else { "Away" }, me: s.SessionId == me })
            })
            .collect();
        WTSFreeMemory(p as _);
        v
    }
}
pub fn person(session: u32, off: bool) -> Did {
    use windows::Win32::System::RemoteDesktop::*;
    unsafe { if off { WTSLogoffSession(None, session, false) } else { WTSDisconnectSession(None, session, false) }.map_err(say) }
}

// ------------------------------------------------------------ connections

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub pid: u32,
    pub tcp: bool,
    pub local: String,
    pub port: u16,
    pub far: String,
    pub far_port: u16,
    /// "Waiting", "Connected"…
    pub state: &'static str,
}
pub fn links() -> Vec<Link> {
    use std::net::{Ipv4Addr, Ipv6Addr};
    use windows::Win32::NetworkManagement::IpHelper::*;
    let mut v = vec![];
    let port = |p: u32| u16::from_be(p as u16);
    let state = |s: u32| match s {
        2 => "Listening",
        3 | 4 => "Connecting",
        5 => "Connected",
        11 => "Closed",
        _ => "Closing",
    };
    let four = |a: u32| Ipv4Addr::from(a.to_ne_bytes()).to_string();
    let six = |a: [u8; 16]| Ipv6Addr::from(a).to_string();
    unsafe {
        let get = |tcp: bool, fam: u32| {
            let mut b = vec![0u64; 8192];
            for _ in 0..5 {
                let mut n = (b.len() * 8) as u32;
                let r = if tcp { GetExtendedTcpTable(Some(b.as_mut_ptr() as _), &mut n, false, fam, TCP_TABLE_OWNER_PID_ALL, 0) } else { GetExtendedUdpTable(Some(b.as_mut_ptr() as _), &mut n, false, fam, UDP_TABLE_OWNER_PID, 0) };
                if r == 0 {
                    return b;
                }
                b.resize(n as usize / 8 + 1024, 0);
            }
            vec![0]
        };
        let b = get(true, 2);
        let t = b.as_ptr() as *const MIB_TCPTABLE_OWNER_PID;
        for r in std::slice::from_raw_parts((*t).table.as_ptr(), (*t).dwNumEntries as usize) {
            let on = r.dwState != 2;
            v.push(Link { pid: r.dwOwningPid, tcp: true, local: four(r.dwLocalAddr), port: port(r.dwLocalPort), far: if on { four(r.dwRemoteAddr) } else { String::new() }, far_port: if on { port(r.dwRemotePort) } else { 0 }, state: state(r.dwState) });
        }
        let b = get(true, 23);
        let t = b.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID;
        for r in std::slice::from_raw_parts((*t).table.as_ptr(), (*t).dwNumEntries as usize) {
            let on = r.dwState != 2;
            v.push(Link { pid: r.dwOwningPid, tcp: true, local: six(r.ucLocalAddr), port: port(r.dwLocalPort), far: if on { six(r.ucRemoteAddr) } else { String::new() }, far_port: if on { port(r.dwRemotePort) } else { 0 }, state: state(r.dwState) });
        }
        let b = get(false, 2);
        let t = b.as_ptr() as *const MIB_UDPTABLE_OWNER_PID;
        for r in std::slice::from_raw_parts((*t).table.as_ptr(), (*t).dwNumEntries as usize) {
            v.push(Link { pid: r.dwOwningPid, tcp: false, local: four(r.dwLocalAddr), port: port(r.dwLocalPort), far: String::new(), far_port: 0, state: "Open" });
        }
        let b = get(false, 23);
        let t = b.as_ptr() as *const MIB_UDP6TABLE_OWNER_PID;
        for r in std::slice::from_raw_parts((*t).table.as_ptr(), (*t).dwNumEntries as usize) {
            v.push(Link { pid: r.dwOwningPid, tcp: false, local: six(r.ucLocalAddr), port: port(r.dwLocalPort), far: String::new(), far_port: 0, state: "Open" });
        }
    }
    v
}

// ------------------------------------------------------------ who holds a file

/// Processes that keep a file, or anything in a folder, open.
pub fn holders(p: &Path) -> Result<Vec<(u32, String)>, String> {
    use windows::Win32::System::RestartManager::*;
    let mut files = vec![];
    if p.is_dir() { gather(p, &mut files, 0) } else { files.push(p.to_path_buf()) }
    if files.is_empty() {
        return Ok(vec![]);
    }
    unsafe {
        let mut s = 0;
        let mut key = [0u16; 64];
        if RmStartSession(&mut s, None, PWSTR(key.as_mut_ptr())).is_err() {
            return Err("Windows would not say".into());
        }
        let names: Vec<HSTRING> = files.iter().map(|f| HSTRING::from(f.as_os_str())).collect();
        let ptrs: Vec<PCWSTR> = names.iter().map(|n| PCWSTR(n.as_ptr())).collect();
        let mut out = Err("Windows would not say".to_string());
        if RmRegisterResources(s, Some(&ptrs), None, None).is_ok() {
            let (mut need, mut n, mut why) = (0, 64, 0);
            let mut b = vec![RM_PROCESS_INFO::default(); 64];
            let mut r = RmGetList(s, &mut need, &mut n, Some(b.as_mut_ptr()), &mut why);
            if r == ERROR_MORE_DATA {
                n = need + 16;
                b.resize(n as usize, Default::default());
                r = RmGetList(s, &mut need, &mut n, Some(b.as_mut_ptr()), &mut why);
            }
            if r.is_ok() {
                let text = |v: &[u16]| String::from_utf16_lossy(&v[..v.iter().position(|c| *c == 0).unwrap_or(v.len())]);
                out = Ok(b[..n as usize].iter().map(|i| (i.Process.dwProcessId, text(&i.strAppName))).collect());
            }
        }
        let _ = RmEndSession(s);
        out
    }
}
fn gather(d: &Path, v: &mut Vec<PathBuf>, deep: usize) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        if v.len() >= 4000 {
            return;
        }
        let Ok(t) = e.file_type() else { continue };
        if t.is_file() {
            v.push(e.path());
        } else if t.is_dir() && deep < 12 {
            gather(&e.path(), v, deep + 1);
        }
    }
}

// ------------------------------------------------------------ cleaning up

#[derive(Clone, Debug)]
pub struct Pile {
    pub name: &'static str,
    pub dirs: Vec<PathBuf>,
    /// leave alone what is younger than this
    pub age: u64,
    /// only files that end like this
    pub like: &'static [&'static str],
    pub bin: bool,
    pub admin: bool,
    pub size: u64,
    pub files: u64,
    pub on: bool,
}
/// Everything here is made again when it is needed. Nothing a person made is in any of these places.
pub fn piles() -> Vec<Pile> {
    let env = |n: &str| PathBuf::from(std::env::var_os(n).filter(|v| !v.is_empty()).unwrap_or("C:\\nowhere".into()));
    let (local, win, data) = (env("LOCALAPPDATA"), env("SystemRoot"), env("ProgramData"));
    let p = |name, dirs: Vec<PathBuf>, age, usual, admin| Pile { name, dirs, age, like: &[], bin: false, admin, size: 0, files: 0, on: usual };
    let mut v = vec![
        p("Temporary files", vec![local.join("Temp")], 3 * 86400, true, false),
        p("Graphics caches", vec![local.join("D3DSCache"), local.join("NVIDIA\\DXCache"), local.join("NVIDIA\\GLCache"), local.join("AMD\\DxCache"), local.join("AMD\\DxcCache")], 86400, false, false),
        p("Crash reports", vec![local.join("CrashDumps"), local.join("Microsoft\\Windows\\WER\\ReportArchive"), local.join("Microsoft\\Windows\\WER\\ReportQueue")], 0, true, false),
        p("Browser caches", browser_caches(&local), 0, false, false),
        p("Windows temporary files", vec![win.join("Temp")], 3 * 86400, false, true),
        p("Downloaded updates", vec![win.join("SoftwareDistribution\\Download")], 7 * 86400, false, true),
        p("Windows crash reports", vec![data.join("Microsoft\\Windows\\WER\\ReportArchive"), data.join("Microsoft\\Windows\\WER\\ReportQueue"), win.join("Minidump")], 0, false, true),
    ];
    v.push(Pile { like: &["thumbcache_", "iconcache_"], ..p("Thumbnails", vec![local.join("Microsoft\\Windows\\Explorer")], 0, false, false) });
    v.push(Pile { bin: true, ..p("Recycle bin", vec![], 0, false, false) });
    v
}
fn browser_caches(local: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    for b in ["Google\\Chrome", "Microsoft\\Edge", "BraveSoftware\\Brave-Browser", "Vivaldi"] {
        for e in std::fs::read_dir(local.join(b).join("User Data")).into_iter().flatten().flatten() {
            for c in ["Cache", "Code Cache", "GPUCache"] {
                let d = e.path().join(c);
                if d.is_dir() {
                    v.push(d);
                }
            }
        }
    }
    for e in std::fs::read_dir(local.join("Mozilla\\Firefox\\Profiles")).into_iter().flatten().flatten() {
        v.push(e.path().join("cache2"));
    }
    v
}
/// Visits every file old enough. A link to somewhere else is never followed: what lies behind it is not ours to touch.
fn visit(d: &Path, before: SystemTime, like: &[&str], deep: usize, f: &mut impl FnMut(&Path, u64)) {
    use std::os::windows::fs::MetadataExt;
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        if m.file_attributes() & 0x400 != 0 {
            continue;
        }
        if m.is_dir() {
            if deep < 40 && like.is_empty() {
                visit(&e.path(), before, like, deep + 1, f);
            }
        } else if m.modified().is_ok_and(|t| t <= before) && m.created().is_ok_and(|t| t <= before) {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if like.is_empty() || like.iter().any(|l| n.starts_with(l)) {
                f(&e.path(), m.len());
            }
        }
    }
}
fn cut(p: &Pile) -> SystemTime {
    SystemTime::now() - Duration::from_secs(p.age)
}
fn plain(d: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(d).is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
}
pub fn weigh(p: &mut Pile) {
    (p.size, p.files) = (0, 0);
    if p.bin {
        use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
        let mut i = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        if unsafe { SHQueryRecycleBinW(None, &mut i) }.is_ok() {
            (p.size, p.files) = (i.i64Size as u64, i.i64NumItems as u64);
        }
        return;
    }
    let (mut size, mut files) = (0, 0);
    for d in p.dirs.iter().filter(|d| plain(d)) {
        visit(d, cut(p), p.like, 0, &mut |_, n| (size, files) = (size + n, files + 1));
    }
    (p.size, p.files) = (size, files);
}
/// Returns how much room it made. Files in use stay.
pub fn clean(p: &Pile) -> u64 {
    if p.bin {
        use windows::Win32::UI::Shell::*;
        let ok = unsafe { SHEmptyRecycleBinW(None, None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) }.is_ok();
        return if ok { p.size } else { 0 };
    }
    let mut freed = 0;
    for d in p.dirs.iter().filter(|d| plain(d)) {
        visit(d, cut(p), p.like, 0, &mut |f, n| {
            if std::fs::remove_file(f).is_ok() {
                freed += n;
            }
        });
        if p.like.is_empty() {
            empties(d, cut(p), 0);
        }
    }
    freed
}
/// Folders left with nothing in them; `remove_dir` refuses all others.
fn empties(d: &Path, before: SystemTime, deep: usize) {
    use std::os::windows::fs::MetadataExt;
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() && m.file_attributes() & 0x400 == 0 && deep < 40 {
            let old = m.created().is_ok_and(|t| t <= before);
            empties(&e.path(), before, deep + 1);
            if old {
                let _ = std::fs::remove_dir(e.path());
            }
        }
    }
}

// ------------------------------------------------------------ things to do about it

#[derive(Clone, Debug, PartialEq)]
pub enum Tip {
    Hung(String),
    Memory(String, u64),
    Busy(String, f32),
    DiskFull(String, u64),
    Uptime(u64),
    Starters(usize),
}
/// What is worth doing something about right now; empty on a good day.
pub fn tips(s: &crate::probe::Snap, avg: &HashMap<String, f32>, starters: usize) -> Vec<Tip> {
    use crate::probe::Kind;
    let mut v = vec![];
    for g in &s.groups {
        if g.hung {
            v.push(Tip::Hung(g.key.to_string()));
        }
    }
    let mut apps: Vec<_> = s.groups.iter().filter(|g| g.kind != Kind::Windows && !g.hung).collect();
    apps.sort_by(|a, b| b.mem.cmp(&a.mem));
    if s.mem_part() > 80.0 && let Some(g) = apps.first().filter(|g| g.mem > s.mem.total / 10) {
        v.push(Tip::Memory(g.key.to_string(), g.mem));
    }
    if let Some(g) = apps.iter().find(|g| avg.get(&*g.key).is_some_and(|c| *c > 25.0)) {
        v.push(Tip::Busy(g.key.to_string(), avg[&*g.key]));
    }
    for d in s.disks.iter().filter(|d| d.total > 0 && d.free < d.total / 20) {
        v.push(Tip::DiskFull(d.name.split_once(' ').map_or(d.name.clone(), |n| n.1.to_string()), d.free));
    }
    if s.up > 14 * 86400 {
        v.push(Tip::Uptime(s.up));
    }
    if starters > 12 {
        v.push(Tip::Starters(starters));
    }
    v.truncate(3);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_come_apart() {
        assert_eq!(arguments("\"C:\\a b\\x.exe\" --one \"two three\""), "--one \"two three\"");
        assert_eq!(arguments("x.exe"), "");
        assert_eq!(arguments("x.exe -a"), "-a");
        assert_eq!(program("\"C:\\a b\\x.exe\" -s"), "C:\\a b\\x.exe");
        assert_eq!(program("C:\\Program Files\\A\\x.exe -s"), "C:\\Program Files\\A\\x.exe");
        assert_eq!(spaced("WindowsTerminal"), "Windows Terminal");
    }
    fn child() -> (std::process::Child, Proc) {
        let c = std::process::Command::new("ping.exe").args(["-n", "60", "127.0.0.1"]).creation_flags(QUIET).stdout(std::process::Stdio::null()).spawn().unwrap();
        let mut p = crate::probe::blank(c.id(), "ping.exe", "C:\\Tools\\Ping\\ping.exe");
        p.own = std::sync::Arc::new(crate::probe::Own { cmd: "ping.exe -n 60 127.0.0.1".into(), ..Default::default() });
        (c, p)
    }
    /// The real thing, on a program of our own.
    #[test]
    fn pauses_slows_and_ends_a_process() {
        let (mut c, p) = child();
        std::thread::sleep(Duration::from_millis(200));
        pause(&p, true).unwrap();
        pause(&p, false).unwrap();
        eco(&p, true).unwrap();
        eco(&p, false).unwrap();
        priority(&p, 0x4000).unwrap();
        let (a, all) = affinity(&p).unwrap();
        assert_eq!(a, all);
        set_affinity(&p, 1).unwrap();
        assert_eq!(affinity(&p).unwrap().0, 1);
        trim(&p).unwrap();
        end(&p).unwrap();
        assert!(!c.wait().unwrap().success());
    }
    /// A number used again must not end somebody else.
    #[test]
    fn the_wrong_process_is_left_alone() {
        let (mut c, mut p) = child();
        p.born = 12345;
        assert!(end(&p).is_err());
        assert!(c.try_wait().unwrap().is_none());
        c.kill().unwrap();
        let mut w = crate::probe::blank(4, "lsass.exe", "C:\\Windows\\System32\\lsass.exe");
        w.pid = std::process::id();
        assert!(end(&w).is_err());
    }
    #[test]
    fn finds_who_holds_a_file() {
        let f = std::env::temp_dir().join(format!("pulse-hold-{}", std::process::id()));
        let open = std::fs::File::create(&f).unwrap();
        assert!(holders(&f).unwrap().iter().any(|h| h.0 == std::process::id()));
        drop(open);
        assert!(holders(&f).unwrap().is_empty());
        std::fs::remove_file(f).unwrap();
    }
    #[test]
    fn finds_its_own_port() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(links().iter().any(|x| x.pid == std::process::id() && x.port == port && x.state == "Listening" && x.local == "127.0.0.1"));
    }
    /// Young files and whatever lies behind a link stay.
    #[test]
    fn cleaning_leaves_young_files_and_links() {
        let d = std::env::temp_dir().join(format!("pulse-clean-{}", std::process::id()));
        let (pile, other) = (d.join("pile"), d.join("other"));
        std::fs::create_dir_all(pile.join("sub")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("mine.txt"), "x").unwrap();
        std::fs::write(pile.join("sub\\a.tmp"), "hello").unwrap();
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(pile.join("door")).arg(&other).creation_flags(QUIET).stdout(std::process::Stdio::null()).status().unwrap().success();
        assert!(made && other.join("mine.txt").exists() && pile.join("door\\mine.txt").exists());
        let mut p = Pile { name: "t", dirs: vec![pile.clone()], age: 3600, like: &[], bin: false, admin: false, size: 0, files: 0, on: true };
        weigh(&mut p);
        assert_eq!((p.size, p.files), (0, 0));
        assert_eq!(clean(&p), 0);
        assert!(pile.join("sub\\a.tmp").exists());
        p.age = 0;
        std::thread::sleep(Duration::from_millis(30));
        weigh(&mut p);
        assert_eq!((p.size, p.files), (5, 1));
        assert_eq!(clean(&p), 5);
        assert!(!pile.join("sub").exists() && other.join("mine.txt").exists());
        std::fs::remove_dir(pile.join("door")).unwrap();
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn lists_are_not_empty() {
        let s = services();
        assert!(s.len() > 50 && s.iter().any(|s| s.running && s.pid > 0 && s.start == 2 && !s.about.is_empty()));
        assert!(people().iter().any(|p| p.me));
        eprintln!("{} services, {} starters ({} on)", s.len(), starters().len(), starters().iter().filter(|s| s.on).count());
    }
}
