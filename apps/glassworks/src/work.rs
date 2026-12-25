//! What is packed, what is installed, and putting one in the place of the other.
use serde::Deserialize;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};
use winreg::RegKey;
use winreg::enums::*;

const PAYLOAD: &[u8] = include_bytes!("../payload.bin");
const HIDDEN: u32 = 0x0800_0000;
const LIST: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall";

pub struct App {
    /// as in the payload and in file names
    pub name: &'static str,
    pub title: &'static str,
    pub line: &'static str,
    /// goes into Program Files, which takes one yes to Windows' question
    pub admin: bool,
    pub icon: &'static [u8],
}
pub const APPS: [App; 5] = [
    App { name: "cut", title: "Cut", line: "Snips and pictures", admin: true, icon: include_bytes!("../assets/cut.png") },
    App { name: "stow", title: "Stow", line: "Files", admin: false, icon: include_bytes!("../assets/stow.png") },
    App { name: "reel", title: "Reel", line: "Films and music", admin: false, icon: include_bytes!("../assets/reel.png") },
    App { name: "pulse", title: "Pulse", line: "Task manager", admin: true, icon: include_bytes!("../assets/pulse.png") },
    App { name: "glint", title: "Glint", line: "Your phone as a webcam", admin: true, icon: include_bytes!("../assets/glint.png") },
];

#[derive(Deserialize, Clone)]
pub struct Packed {
    pub name: String,
    pub version: String,
    #[allow(dead_code)]
    pub size: u64,
    at: usize,
    len: usize,
}
pub fn packed() -> Vec<Packed> {
    let n = u32::from_le_bytes(PAYLOAD[..4].try_into().unwrap()) as usize;
    serde_json::from_slice(&PAYLOAD[4..4 + n]).unwrap_or_default()
}
/// Puts the files of one app into `dir`.
pub fn unpack(name: &str, dir: &Path) -> Result<(), String> {
    let p = packed().into_iter().find(|p| p.name == name).ok_or("It is not in this download")?;
    let start = 4 + u32::from_le_bytes(PAYLOAD[..4].try_into().unwrap()) as usize + p.at;
    let e = |e: std::io::Error| e.to_string();
    let mut z = zstd::Decoder::new(&PAYLOAD[start..start + p.len]).map_err(e)?;
    z.window_log_max(31).map_err(e)?;
    std::fs::create_dir_all(dir).map_err(e)?;
    loop {
        let mut n = [0u8; 4];
        match z.read(&mut n).map_err(e)? {
            0 => return Ok(()),
            k => z.read_exact(&mut n[k..]).map_err(e)?,
        }
        let mut name = vec![0u8; u32::from_le_bytes(n) as usize];
        z.read_exact(&mut name).map_err(e)?;
        let name = String::from_utf8(name).map_err(|_| "Damaged download")?;
        // plain file names only
        if Path::new(&name).file_name() != Some(name.as_ref()) {
            return Err("Damaged download".into());
        }
        let mut len = [0u8; 8];
        z.read_exact(&mut len).map_err(e)?;
        let len = u64::from_le_bytes(len);
        let mut f = std::fs::File::create(dir.join(name)).map_err(e)?;
        if std::io::copy(&mut (&mut z).take(len), &mut f).map_err(e)? != len {
            return Err("Damaged download".into());
        }
    }
}

fn env(n: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(n).unwrap_or_default())
}
fn folders(a: &App) -> [PathBuf; 2] {
    [env("ProgramFiles").join(a.title), env("LOCALAPPDATA").join("Programs").join(a.title)]
}
pub fn exe_of(a: &App) -> Option<PathBuf> {
    folders(a).into_iter().map(|d| d.join(format!("{}.exe", a.name))).find(|p| p.is_file())
}
/// The version that is installed, if any.
pub fn installed(a: &App) -> Option<String> {
    exe_of(a)?;
    let v = [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().find_map(|h| RegKey::predef(h).open_subkey(format!("{LIST}\\{}", a.title)).ok()?.get_value::<String, _>("DisplayVersion").ok());
    Some(v.unwrap_or_default())
}
fn numbers(v: &str) -> Vec<u32> {
    v.split('.').map(|n| n.parse().unwrap_or(0)).collect()
}
pub fn newer(packed: &str, have: &str) -> bool {
    numbers(packed) > numbers(have)
}

pub fn elevated() -> bool {
    unsafe { IsUserAnAdmin().as_bool() }
}
fn run(exe: &Path, arg: &str) -> Result<(), String> {
    let s = Command::new(exe).arg(arg).creation_flags(HIDDEN).status().map_err(|e| e.to_string())?;
    if s.success() { Ok(()) } else { Err("It could not be installed".into()) }
}
fn stage(at: PathBuf, name: &str, arg: &str) -> Result<(), String> {
    let r = unpack(name, &at).and_then(|_| run(&at.join(format!("{name}.exe")), arg));
    // only what was just unpacked is in there
    let _ = std::fs::remove_dir_all(&at);
    r
}
/// Without any rights beyond the user's own.
pub fn install_here(a: &App) -> Result<(), String> {
    stage(env("LOCALAPPDATA").join("Glassworks").join(format!("{}-{}", a.name, std::process::id())), a.name, "--install")
}
/// The administrator's part: `--admin cut pulse`. Which of them failed is told as bits of the exit code.
pub fn admin(names: &[String]) -> i32 {
    if !elevated() {
        return 255;
    }
    let mut bad = 0;
    for (i, a) in APPS.iter().enumerate().filter(|(_, a)| a.admin && names.iter().any(|n| n == a.name)) {
        // under Program Files, where nobody without rights can swap a file before it runs
        let at = env("ProgramFiles").join("Glassworks").join(format!("{}-{}", a.name, std::process::id()));
        if stage(at, a.name, if a.name == "pulse" { "--install-full" } else { "--install" }).is_err() {
            bad |= 1 << i;
        }
    }
    let _ = std::fs::remove_dir(env("ProgramFiles").join("Glassworks"));
    bad
}
/// Asks Windows once, then installs all of them. None if the answer was no.
pub fn install_as_admin(names: &[&str]) -> Option<i32> {
    let (f, a) = (HSTRING::from(std::env::current_exe().ok()?.as_os_str()), HSTRING::from(format!("--admin {}", names.join(" "))));
    unsafe {
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS, lpVerb: w!("runas"), lpFile: PCWSTR(f.as_ptr()), lpParameters: PCWSTR(a.as_ptr()), nShow: SW_HIDE.0, ..Default::default() };
        ShellExecuteExW(&mut i).ok()?;
        WaitForSingleObject(i.hProcess, INFINITE);
        let mut c = 255;
        let _ = GetExitCodeProcess(i.hProcess, &mut c);
        let _ = CloseHandle(i.hProcess);
        Some(c as i32)
    }
}
pub fn open(a: &App) -> bool {
    exe_of(a).is_some_and(|p| Command::new(p).spawn().is_ok())
}
/// The app removes itself, and asks for what it needs.
pub fn remove(a: &App) {
    if let Some(p) = exe_of(a) {
        let _ = Command::new(p).arg("--uninstall").status();
        // its files go a moment after it has ended, or not at all if the answer was no
        for _ in 0..40 {
            if exe_of(a).is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
}

// ------------------------------------------------ Glassworks itself

fn home() -> PathBuf {
    env("LOCALAPPDATA").join("Programs\\Glassworks")
}
fn shortcut() -> PathBuf {
    env("APPDATA").join("Microsoft\\Windows\\Start Menu\\Programs\\Glassworks.lnk")
}
fn powershell(s: &str) -> Command {
    let mut c = Command::new("powershell.exe");
    c.args(["-NoProfile", "-NonInteractive", "-Command", s]).creation_flags(HIDDEN);
    c
}
fn quoted(p: &Path) -> String {
    p.to_string_lossy().replace('\'', "''")
}
/// Keeps this window at hand in the Start menu.
pub fn stay() -> std::io::Result<()> {
    let (me, there) = (std::env::current_exe()?, home().join("Glassworks.exe"));
    if me == there {
        return Ok(());
    }
    std::fs::create_dir_all(home())?;
    std::fs::copy(&me, &there)?;
    std::fs::write(home().join("LICENSES.txt"), include_bytes!("../LICENSES.txt"))?;
    let _ = powershell(&format!("$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Description='Glassworks';$s.Save()", quoted(&shortcut()), quoted(&there), quoted(&home()))).status();
    let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!("{LIST}\\Glassworks"))?;
    for (n, v) in [("DisplayName", "Glassworks".to_string()), ("DisplayVersion", env!("CARGO_PKG_VERSION").into()), ("DisplayIcon", format!("{},0", there.display())), ("InstallLocation", home().display().to_string()), ("UninstallString", format!("\"{}\" --uninstall", there.display()))] {
        k.set_value(n, &v)?;
    }
    k.set_value("NoModify", &1u32)?;
    k.set_value("NoRepair", &1u32)
}
pub fn leave() {
    let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(format!("{LIST}\\Glassworks"));
    let _ = std::fs::remove_file(shortcut());
    unsafe { MessageBoxW(None, w!("Glassworks has been removed. The apps it installed stay."), w!("Glassworks"), MB_OK) };
    if std::env::current_exe().is_ok_and(|e| e.parent() == Some(&home())) {
        // a running program cannot delete itself
        let d = quoted(&home());
        let _ = powershell(&format!("Start-Sleep 2; 'Glassworks.exe','LICENSES.txt' | % {{ Remove-Item -LiteralPath (Join-Path '{d}' $_) -EA 0 }}; Remove-Item -LiteralPath '{d}' -EA 0")).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(newer("2.10.0", "2.9.1") && newer("1.0.0", "") && !newer("2.0.0", "2.0.0") && !newer("1.9.0", "2.0.0"));
    }
    #[test]
    fn everything_unpacks() {
        for p in packed() {
            let d = std::env::temp_dir().join(format!("glassworks-test-{}-{}", p.name, std::process::id()));
            unpack(&p.name, &d).unwrap();
            let size: u64 = std::fs::read_dir(&d).unwrap().map(|f| f.unwrap().metadata().unwrap().len()).sum();
            assert!(d.join(format!("{}.exe", p.name)).is_file() && size == p.size, "{}", p.name);
            std::fs::remove_dir_all(d).unwrap();
        }
    }
    #[test]
    fn no_rights_no_admin() {
        if !elevated() {
            assert_eq!(admin(&["cut".into()]), 255);
        }
    }
}
