//! Doing things to files. Copying, moving and deleting go through Windows' own file engine, so permissions,
//! long paths, the Recycle Bin and "file in use" all behave as they should. Everything here can be undone
//! except erasing for good.
use crate::files::{Entry, Kind, count, ext, free_path, stem, unix};
use std::cell::RefCell;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HRESULT, HSTRING, Interface, PCWSTR, Ref, Result, implement, w};

const NO_WINDOW: u32 = 0x0800_0000;

// ------------------------------------------------------------ jobs

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Clash {
    Replace,
    KeepBoth,
}
#[derive(Clone, Debug)]
pub enum Job {
    Copy { from: Vec<PathBuf>, to: PathBuf, clash: Clash },
    Move { from: Vec<PathBuf>, to: PathBuf, clash: Clash },
    /// exact new places, one by one: renaming, tidying, undoing. Never replaces anything.
    /// `sweep` lists folders to take away afterwards if nothing is left in them.
    Place { pairs: Vec<(PathBuf, PathBuf)>, said: String, sweep: Vec<PathBuf> },
    Recycle(Vec<PathBuf>),
    Erase(Vec<PathBuf>),
    /// (where it lies in the bin, where it was)
    Restore(Vec<(PathBuf, PathBuf)>),
    Extract(Vec<PathBuf>),
    Zip { from: Vec<PathBuf>, to: PathBuf },
}
#[derive(Clone, Debug, PartialEq)]
pub enum Undo {
    /// moves back, and the folders that were made for it
    Place(Vec<(PathBuf, PathBuf)>, Vec<PathBuf>),
    Recycle(Vec<PathBuf>),
    Restore(Vec<(PathBuf, PathBuf)>),
}
impl Undo {
    pub fn job(self) -> Job {
        match self {
            Undo::Place(pairs, sweep) => Job::Place { pairs, said: "Put back".into(), sweep },
            Undo::Recycle(v) => Job::Recycle(v),
            Undo::Restore(v) => Job::Restore(v),
        }
    }
}
#[derive(Default)]
pub struct Progress {
    pub text: String,
    /// thousandths; 0 means it cannot be told
    pub part: AtomicU32,
    pub stop: AtomicBool,
    pub since: Option<std::time::Instant>,
}
#[derive(Debug, Default, Clone)]
pub struct Outcome {
    pub said: String,
    pub undo: Option<Undo>,
    pub trouble: Option<String>,
    /// new things, to be pointed out
    pub made: Vec<PathBuf>,
    pub was_undo: bool,
}

fn label(j: &Job) -> String {
    let n = |v: usize| count(v, "item");
    match j {
        Job::Copy { from, .. } => format!("Copying {}", n(from.len())),
        Job::Move { from, .. } => format!("Moving {}", n(from.len())),
        Job::Place { pairs, .. } => format!("Placing {}", n(pairs.len())),
        Job::Recycle(v) => format!("Deleting {}", n(v.len())),
        Job::Erase(v) => format!("Erasing {}", n(v.len())),
        Job::Restore(v) => format!("Restoring {}", n(v.len())),
        Job::Extract(_) => "Unpacking".into(),
        Job::Zip { .. } => "Packing".into(),
    }
}
/// Starts a job on its own thread; `done` hears about it when it ends.
pub fn start(job: Job, owner: isize, was_undo: bool, done: impl FnOnce(Outcome) + Send + 'static) -> Arc<Progress> {
    let p = Arc::new(Progress { text: label(&job), since: Some(std::time::Instant::now()), ..Default::default() });
    let q = p.clone();
    std::thread::spawn(move || {
        let _com = Com::new();
        let mut o = run(job, owner, &q);
        o.was_undo = was_undo;
        done(o);
    });
    p
}

/// COM on this thread, for as long as it lives.
pub struct Com;
impl Com {
    pub fn new() -> Com {
        unsafe {
            let _ = OleInitialize(None);
        }
        Com
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { OleUninitialize() }
    }
}

type Pairs = Rc<RefCell<Vec<(PathBuf, PathBuf)>>>;
#[implement(IFileOperationProgressSink)]
struct Sink {
    p: Arc<Progress>,
    /// (what it was, what it became)
    made: Pairs,
}
fn item_path(i: Ref<IShellItem>) -> Option<PathBuf> {
    unsafe {
        let s = i.as_ref()?.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok()?;
        let p = s.to_string().ok();
        CoTaskMemFree(Some(s.0 as _));
        p.map(PathBuf::from)
    }
}
impl Sink {
    fn go_on(&self) -> Result<()> {
        if self.p.stop.load(Relaxed) { Err(E_ABORT.into()) } else { Ok(()) }
    }
    fn note(&self, hr: HRESULT, a: Ref<IShellItem>, b: Ref<IShellItem>) -> Result<()> {
        if hr.is_ok()
            && let (Some(a), Some(b)) = (item_path(a), item_path(b))
        {
            self.made.borrow_mut().push((a, b));
        }
        Ok(())
    }
}
#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.go_on()
    }
    fn PostRenameItem(&self, _: u32, a: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, b: Ref<IShellItem>) -> Result<()> {
        self.note(hr, a, b)
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.go_on()
    }
    fn PostMoveItem(&self, _: u32, a: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, b: Ref<IShellItem>) -> Result<()> {
        self.note(hr, a, b)
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.go_on()
    }
    fn PostCopyItem(&self, _: u32, a: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, b: Ref<IShellItem>) -> Result<()> {
        self.note(hr, a, b)
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> Result<()> {
        self.go_on()
    }
    fn PostDeleteItem(&self, _: u32, a: Ref<IShellItem>, hr: HRESULT, b: Ref<IShellItem>) -> Result<()> {
        self.note(hr, a, b)
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, total: u32, sofar: u32) -> Result<()> {
        if total > 0 {
            self.p.part.store((sofar as u64 * 1000 / total as u64) as u32, Relaxed);
        }
        self.go_on()
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

/// The shell only knows backslashes.
fn wide(p: &Path) -> HSTRING {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let w: Vec<u16> = p.as_os_str().encode_wide().map(|c| if c == b'/' as u16 { b'\\' as u16 } else { c }).collect();
    HSTRING::from(std::ffi::OsString::from_wide(&w))
}
fn shell_item(p: &Path) -> Result<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&wide(p), None) }
}
/// "RUNNER~1" is "runneradmin": the shell answers with long names, whatever it was asked with.
fn long(p: &Path) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    let mut b = vec![0u16; 32_768];
    let n = unsafe { windows::Win32::Storage::FileSystem::GetLongPathNameW(&wide(p), Some(&mut b)) } as usize;
    if n == 0 || n >= b.len() { p.to_path_buf() } else { std::ffi::OsString::from_wide(&b[..n]).into() }
}
/// Runs one batch through Windows. Returns what happened to the items asked for, and any complaint.
fn engine(p: &Arc<Progress>, owner: isize, flags: FILEOPERATION_FLAGS, asked: &[PathBuf], fill: impl FnOnce(&IFileOperation) -> Result<()>) -> (Vec<(PathBuf, PathBuf)>, Option<String>) {
    // folders report every child too; only the things asked for matter. Looked up now, while they are still there
    let want: std::collections::HashSet<String> = asked.iter().map(|p| long(p).to_string_lossy().replace('/', "\\").to_lowercase()).collect();
    let made = Pairs::default();
    let r = (|| -> Result<bool> { unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        op.SetOperationFlags(flags | FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | FOFX_ADDUNDORECORD | FOF_SILENT)?;
        if owner != 0 {
            let _ = op.SetOwnerWindow(HWND(owner as _));
        }
        let sink: IFileOperationProgressSink = Sink { p: p.clone(), made: made.clone() }.into();
        op.Advise(&sink)?;
        fill(&op)?;
        op.PerformOperations()?;
        Ok(op.GetAnyOperationsAborted().is_ok_and(|b| b.as_bool())) }
    })();
    let v: Vec<_> = made.borrow().iter().filter(|(a, _)| want.contains(&a.to_string_lossy().to_lowercase())).cloned().collect();
    let trouble = match r {
        Ok(false) => None,
        Ok(true) => Some("Stopped".into()),
        Err(_) if p.stop.load(Relaxed) => Some("Stopped".into()),
        Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => Some("Stopped".into()),
        Err(e) => Some(reason(&e.message(), e.code())),
    };
    (v, trouble)
}
fn reason(m: &str, code: HRESULT) -> String {
    let m = m.trim().trim_end_matches('.');
    if m.is_empty() { format!("Windows refused (0x{:08X})", code.0 as u32) } else { m.to_string() }
}
fn place(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

pub fn run(job: Job, owner: isize, p: &Arc<Progress>) -> Outcome {
    let n = |v: usize| count(v, "item");
    match job {
        Job::Copy { from, to, clash } | Job::Move { from, to, clash } if from.is_empty() => {
            let _ = (to, clash);
            Outcome::default()
        }
        Job::Copy { from, to, clash } => {
            let f = if clash == Clash::KeepBoth { FOF_RENAMEONCOLLISION } else { FOF_NOCONFIRMATION };
            // what is being replaced cannot come back, so it is not offered as an undo
            let there: Vec<bool> = from.iter().map(|s| to.join(s.file_name().unwrap_or_default()).exists()).collect();
            let (made, trouble) = engine(p, owner, f, &from, |op| unsafe {
                let dest = shell_item(&to)?;
                for s in &from {
                    op.CopyItem(&shell_item(s)?, &dest, None, None)?;
                }
                Ok(())
            });
            let new: Vec<PathBuf> = made.iter().map(|m| m.1.clone()).collect();
            let undo = (!new.is_empty() && (clash == Clash::KeepBoth || !there.contains(&true))).then(|| Undo::Recycle(new.clone()));
            Outcome { said: format!("{} copied to {}", n(new.len()), place(&to)), undo, trouble, made: new, was_undo: false }
        }
        Job::Move { from, to, clash } => {
            let f = if clash == Clash::KeepBoth { FOF_RENAMEONCOLLISION } else { FOF_NOCONFIRMATION };
            let there = from.iter().any(|s| to.join(s.file_name().unwrap_or_default()).exists());
            let (made, trouble) = engine(p, owner, f, &from, |op| unsafe {
                let dest = shell_item(&to)?;
                for s in from.iter().filter(|s| s.parent() != Some(&to)) {
                    op.MoveItem(&shell_item(s)?, &dest, None, None)?;
                }
                Ok(())
            });
            let new: Vec<PathBuf> = made.iter().map(|m| m.1.clone()).collect();
            let undo = (!new.is_empty() && (clash == Clash::KeepBoth || !there)).then(|| Undo::Place(made.iter().map(|(a, b)| (b.clone(), a.clone())).collect(), vec![]));
            Outcome { said: format!("{} moved to {}", n(new.len()), place(&to)), undo, trouble, made: new, was_undo: false }
        }
        Job::Place { pairs, said, sweep } => {
            let mut new_dirs: Vec<PathBuf> = vec![];
            let asked: Vec<PathBuf> = pairs.iter().map(|x| x.0.clone()).collect();
            let mut taken = std::collections::HashSet::new();
            let (made, trouble) = engine(p, owner, FOF_NOCONFIRMATION | FOF_RENAMEONCOLLISION, &asked, |op| unsafe {
                for (a, b) in &pairs {
                    if a == b {
                        continue;
                    }
                    let same = a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase();
                    let mut b = if same { b.clone() } else { free_path(b) };
                    // two files in one batch may want the same name
                    let mut i = 2;
                    while !taken.insert(b.to_string_lossy().to_lowercase()) {
                        let n = place(&b);
                        b = free_path(&b.with_file_name(format!("{} ({i}){}", stem(&n), &n[stem(&n).len()..])));
                        i += 1;
                    }
                    let dir = b.parent().unwrap_or(Path::new("\\"));
                    let name = HSTRING::from(place(&b));
                    if a.parent() == Some(dir) {
                        op.RenameItem(&shell_item(a)?, &name, None)?;
                    } else {
                        // deepest first, the order they can be taken away again
                        let fresh: Vec<PathBuf> = dir.ancestors().take_while(|d| !d.exists()).map(|d| d.to_path_buf()).collect();
                        let _ = std::fs::create_dir_all(dir);
                        new_dirs.splice(0..0, fresh);
                        op.MoveItem(&shell_item(a)?, &shell_item(dir)?, &name, None)?;
                    }
                }
                Ok(())
            });
            for d in &sweep {
                let _ = std::fs::remove_dir(d);
            }
            let undo = (!made.is_empty()).then(|| Undo::Place(made.iter().rev().map(|(a, b)| (b.clone(), a.clone())).collect(), new_dirs));
            Outcome { said, undo, trouble, made: made.into_iter().map(|m| m.1).collect(), was_undo: false }
        }
        Job::Recycle(v) => {
            // things too big for the bin still get Windows' own warning first
            let (made, trouble) = engine(p, owner, FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOFX_RECYCLEONDELETE, &v, |op| unsafe {
                for s in &v {
                    op.DeleteItem(&shell_item(s)?, None)?;
                }
                Ok(())
            });
            let gone = v.iter().filter(|s| std::fs::symlink_metadata(s).is_err()).count();
            let back: Vec<_> = made.into_iter().filter(|(_, b)| b.to_string_lossy().to_lowercase().contains("$recycle.bin")).map(|(a, b)| (b, a)).collect();
            Outcome { said: format!("{} moved to the bin", n(gone)), undo: (!back.is_empty()).then_some(Undo::Restore(back)), trouble, ..Default::default() }
        }
        Job::Erase(v) => {
            let mut trouble = None;
            let mut done = 0;
            for (i, s) in v.iter().enumerate() {
                if p.stop.load(Relaxed) {
                    trouble = Some("Stopped".into());
                    break;
                }
                match erase(s) {
                    Ok(_) => done += 1,
                    Err(e) => trouble = Some(format!("{}: {e}", place(s))),
                }
                p.part.store(((i + 1) * 1000 / v.len()) as u32, Relaxed);
            }
            Outcome { said: format!("{} erased", n(done)), trouble, ..Default::default() }
        }
        Job::Restore(v) => {
            let (mut made, mut trouble) = (vec![], None);
            for (bin, home) in v {
                if let Some(d) = home.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let to = free_path(&home);
                match std::fs::rename(&bin, &to) {
                    Ok(_) => {
                        let _ = std::fs::remove_file(slip(&bin));
                        made.push(to);
                    }
                    Err(e) => trouble = Some(format!("{}: {e}", place(&home))),
                }
            }
            Outcome { said: format!("{} restored", n(made.len())), undo: (!made.is_empty()).then(|| Undo::Recycle(made.clone())), trouble, made, was_undo: false }
        }
        Job::Extract(v) => {
            let (mut made, mut trouble) = (vec![], None);
            for a in &v {
                let to = free_path(&a.with_file_name(plain_stem(&place(a))));
                if let Err(e) = std::fs::create_dir(&to) {
                    trouble = Some(e.to_string());
                    continue;
                }
                match tar(p, &["-xf".as_ref(), a.as_os_str(), "-C".as_ref(), to.as_os_str()], None) {
                    Ok(_) => made.push(lift(&to)),
                    Err(e) => {
                        trouble = Some(format!("{} could not be unpacked. {e}", place(a)));
                        // only goes if nothing came out
                        if std::fs::remove_dir(&to).is_err() {
                            made.push(to);
                        }
                    }
                }
            }
            Outcome { said: format!("Unpacked {}", made.first().map(|m| place(m)).unwrap_or_default()), undo: (!made.is_empty()).then(|| Undo::Recycle(made.clone())), trouble, made, was_undo: false }
        }
        Job::Zip { from, to } => {
            let to = free_path(&to);
            let dir = from[0].parent().unwrap_or(Path::new("\\")).to_path_buf();
            let names: Vec<std::ffi::OsString> = from.iter().map(|f| { let mut s = std::ffi::OsString::from("./"); s.push(f.strip_prefix(&dir).unwrap_or(f)); s }).collect();
            let mut args: Vec<&std::ffi::OsStr> = vec!["-a".as_ref(), "-cf".as_ref(), to.as_os_str()];
            args.extend(names.iter().map(|n| n.as_os_str()));
            match tar(p, &args, Some(&dir)) {
                Ok(_) => Outcome { said: format!("{} is ready", place(&to)), undo: Some(Undo::Recycle(vec![to.clone()])), made: vec![to], ..Default::default() },
                Err(e) => {
                    let _ = std::fs::remove_file(&to);
                    Outcome { trouble: Some(e), ..Default::default() }
                }
            }
        }
    }
}
fn erase(p: &Path) -> std::io::Result<()> {
    let m = std::fs::symlink_metadata(p)?;
    let r = if m.is_dir() && !m.file_type().is_symlink() {
        std::fs::remove_dir_all(p)
    } else if m.is_dir() {
        std::fs::remove_dir(p)
    } else {
        #[allow(clippy::permissions_set_readonly_false)]
        if m.permissions().readonly() {
            let mut w = m.permissions();
            w.set_readonly(false);
            let _ = std::fs::set_permissions(p, w);
        }
        std::fs::remove_file(p)
    };
    if r.is_ok() && p.to_string_lossy().to_lowercase().contains("$recycle.bin") {
        let _ = std::fs::remove_file(slip(p));
    }
    r
}
fn plain_stem(n: &str) -> String {
    let s = stem(n);
    if ext(s) == "tar" { stem(s) } else { s }.trim().to_string()
}
/// A zip that holds a single folder of the same name should not become a folder in a folder.
fn lift(dir: &Path) -> PathBuf {
    let v: Vec<_> = std::fs::read_dir(dir).map(|r| r.flatten().collect()).unwrap_or_default();
    if let [one] = &v[..]
        && one.path().is_dir()
        && one.file_name().to_string_lossy().eq_ignore_ascii_case(&place(dir))
    {
        let tmp = free_path(&dir.with_file_name(format!("{} unpacking", place(dir))));
        if std::fs::rename(one.path(), &tmp).is_ok() && std::fs::remove_dir(dir).is_ok() && std::fs::rename(&tmp, dir).is_err() {
            return tmp;
        }
    }
    dir.to_path_buf()
}
/// Windows comes with bsdtar, which reads zip, 7z, rar, tar and iso.
fn tar_exe() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\tar.exe")
}
fn tar(p: &Progress, args: &[&std::ffi::OsStr], dir: Option<&Path>) -> std::result::Result<(), String> {
    let mut c = std::process::Command::new(tar_exe());
    c.args(args).creation_flags(NO_WINDOW).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
    if let Some(d) = dir {
        c.current_dir(d);
    }
    let mut k = c.spawn().map_err(|e| e.to_string())?;
    let mut err = k.stderr.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut s = vec![];
        let _ = std::io::Read::read_to_end(&mut err, &mut s);
        String::from_utf8_lossy(&s).into_owned()
    });
    loop {
        if p.stop.load(Relaxed) {
            let _ = k.kill();
            let _ = k.wait();
            return Err("Stopped".into());
        }
        if let Some(s) = k.try_wait().map_err(|e| e.to_string())? {
            let e = reader.join().unwrap_or_default();
            let e = e.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim_start_matches("tar.exe: ").to_string();
            return if s.success() {
                Ok(())
            } else if e.to_lowercase().contains("passphrase") || e.to_lowercase().contains("encrypt") {
                Err("It is locked with a password, which Stow cannot open yet".into())
            } else {
                Err(e)
            };
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
}
/// First names inside an archive, for a look without unpacking.
pub fn peek_archive(a: &Path) -> Vec<String> {
    use std::io::BufRead;
    let Ok(mut k) = std::process::Command::new(tar_exe()).arg("-tf").arg(a).creation_flags(NO_WINDOW).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn() else { return vec![] };
    let v = std::io::BufReader::new(k.stdout.take().unwrap()).split(b'\n').take(400).flatten().map(|l| String::from_utf8_lossy(&l).trim().to_string()).collect();
    let _ = k.kill();
    let _ = k.wait();
    v
}

// ------------------------------------------------------------ the bin

/// `$Rabc.txt` holds the file, `$Iabc.txt` the slip saying where it came from.
fn slip(r: &Path) -> PathBuf {
    r.with_file_name(place(r).replacen("$R", "$I", 1))
}
fn my_sid() -> Option<String> {
    use windows::Win32::Security::{Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).ok()?;
        let mut b = [0u64; 64];
        let mut n = 0;
        let r = GetTokenInformation(t, TokenUser, Some(b.as_mut_ptr() as _), 512, &mut n);
        let _ = CloseHandle(t);
        r.ok()?;
        let mut s = windows::core::PWSTR::null();
        ConvertSidToStringSidW((*(b.as_ptr() as *const TOKEN_USER)).User.Sid, &mut s).ok()?;
        let v = s.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(s.0 as _)));
        v
    }
}
pub fn bin() -> Vec<Entry> {
    let Some(sid) = my_sid() else { return vec![] };
    let mut out = vec![];
    for d in crate::files::drives() {
        let dir = d.path.join("$Recycle.Bin").join(&sid);
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let n = f.file_name().to_string_lossy().into_owned();
            if !n.starts_with("$I") {
                continue;
            }
            let real = dir.join(n.replacen("$I", "$R", 1));
            let (Ok(b), Ok(m)) = (std::fs::read(f.path()), std::fs::symlink_metadata(&real)) else { continue };
            let Some((size, when, home)) = read_slip(&b) else { continue };
            let mut e = Entry::new(real, &m, false);
            e.name = place(&home);
            e.nice = e.name.clone();
            e.kind = if e.dir { Kind::Folder } else { Kind::of(&ext(&e.name)) };
            (e.size, e.modified, e.created) = (size, when, when);
            e.note = home.to_string_lossy().into_owned();
            out.push(e);
        }
    }
    out
}
fn read_slip(b: &[u8]) -> Option<(u64, i64, PathBuf)> {
    let q = |i: usize| b.get(i..i + 8).map(|x| u64::from_le_bytes(x.try_into().unwrap()));
    let text = match q(0)? {
        1 => b.get(24..)?,
        2 => b.get(28..)?,
        _ => return None,
    };
    let w: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    Some((q(8)?, unix(q(16)?), PathBuf::from(String::from_utf16_lossy(&w))))
}
pub fn empty_bin() -> std::result::Result<(), String> {
    // no question (Stow has asked), no window, no sound
    unsafe { SHEmptyRecycleBinW(None, None, 1 | 2 | 4).map_err(|e| e.message()) }
}

// ------------------------------------------------------------ clipboard, shared with every other program

struct Clip;
impl Clip {
    fn open() -> Option<Clip> {
        for _ in 0..12 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Clip);
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        None
    }
}
impl Drop for Clip {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}
unsafe fn give(format: u32, bytes: &[u8]) {
    unsafe {
        let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return };
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            return;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(h);
        let _ = SetClipboardData(format, Some(HANDLE(h.0)));
    }
}
fn effect_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) }
}
pub fn clip_files(paths: &[PathBuf], cut: bool) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let Some(_c) = Clip::open() else { return false };
    // header: offset of the list, then "these are wide characters"
    let mut b = vec![0u8; 20];
    b[0] = 20;
    b[16] = 1;
    for p in paths {
        p.as_os_str().encode_wide().chain([0]).for_each(|c| b.extend(c.to_le_bytes()));
    }
    b.extend([0, 0]);
    unsafe {
        let _ = EmptyClipboard();
        give(CF_HDROP.0 as u32, &b);
        give(effect_format(), &(if cut { 2u32 } else { 5 }).to_le_bytes());
    }
    true
}
/// Files waiting on the clipboard, and whether they were cut.
pub fn clip_read() -> Option<(Vec<PathBuf>, bool)> {
    unsafe {
        IsClipboardFormatAvailable(CF_HDROP.0 as u32).ok()?;
        let _c = Clip::open()?;
        let h = GetClipboardData(CF_HDROP.0 as u32).ok()?;
        let d = HDROP(h.0);
        let v = (0..DragQueryFileW(d, u32::MAX, None))
            .map(|i| {
                let mut b = vec![0u16; DragQueryFileW(d, i, None) as usize + 1];
                let n = DragQueryFileW(d, i, Some(&mut b)) as usize;
                PathBuf::from(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&b[..n]))
            })
            .collect();
        let mut cut = false;
        if let Ok(e) = GetClipboardData(effect_format()) {
            let g = HGLOBAL(e.0);
            let p = GlobalLock(g) as *const u32;
            if !p.is_null() {
                cut = p.read_unaligned() & 2 != 0;
                let _ = GlobalUnlock(g);
            }
        }
        Some((v, cut))
    }
}
pub fn clip_text() -> Option<String> {
    unsafe {
        let _c = Clip::open()?;
        let g = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?.0);
        let p = GlobalLock(g) as *const u16;
        if p.is_null() {
            return None;
        }
        let most = GlobalSize(g) / 2;
        let s = std::slice::from_raw_parts(p, most);
        let s = String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(most)]);
        let _ = GlobalUnlock(g);
        Some(s)
    }
}
pub fn clip_clear() {
    if let Some(_c) = Clip::open() {
        let _ = unsafe { EmptyClipboard() };
    }
}

// ------------------------------------------------------------ handing files to Windows and other programs

/// A set of files as the shell sees them.
fn array(paths: &[PathBuf]) -> Result<IShellItemArray> {
    unsafe {
        let mut ids: Vec<*const ITEMIDLIST> = vec![];
        for p in paths {
            let mut id = std::ptr::null_mut();
            if SHParseDisplayName(&wide(p), None, &mut id, 0, None).is_ok() {
                ids.push(id);
            }
        }
        let r = if ids.is_empty() { Err(E_INVALIDARG.into()) } else { SHCreateShellItemArrayFromIDLists(&ids) };
        ids.iter().for_each(|i| ILFree(Some(*i)));
        r
    }
}
/// Hands a drag that has left the window over to Windows. Returns once it is dropped or given up.
pub fn drag_out(hwnd: isize, paths: &[PathBuf]) {
    unsafe {
        if let Ok(d) = array(paths).and_then(|a| a.BindToHandler::<_, IDataObject>(None, &BHID_DataObject)) {
            let _ = SHDoDragDrop(Some(HWND(hwnd as _)), &d, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK);
        }
    }
}
fn shell(verb: Option<&str>, what: &Path, args: Option<String>, dir: Option<PathBuf>) {
    let (verb, what) = (verb.map(HSTRING::from), what.to_path_buf());
    // a slow program must not hold up the window
    std::thread::spawn(move || {
        let _com = Com::new();
        let f = HSTRING::from(what.as_os_str());
        let a = args.map(HSTRING::from);
        let d = dir.map(|d| HSTRING::from(d.as_os_str()));
        let p = |h: &Option<HSTRING>| h.as_ref().map(|h| PCWSTR(h.as_ptr())).unwrap_or(PCWSTR::null());
        unsafe { ShellExecuteW(None, p(&verb), &f, p(&a), p(&d), SW_SHOWNORMAL) };
        // some handlers finish starting through messages to this thread
        pump(1500);
    });
}
/// Cut, the picture viewer of the family, if it is installed.
pub fn cut() -> Option<PathBuf> {
    let c = PathBuf::from(std::env::var_os("ProgramFiles")?).join("Cut\\cut.exe");
    c.is_file().then_some(c)
}
/// What Cut can show. Everything else goes to the program Windows has for it.
fn for_cut(p: &Path) -> bool {
    let e = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    ["png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "dib", "tif", "tiff", "ico", "heic", "heif", "avif", "jxr", "wdp"].contains(&e.as_str())
}
pub fn open(p: &Path) {
    if for_cut(p)
        && let Some(c) = cut()
        && std::process::Command::new(c).arg(p).spawn().is_ok()
    {
        return;
    }
    shell(None, p, None, p.parent().map(|d| d.to_path_buf()));
}
pub fn open_admin(p: &Path) {
    shell(Some("runas"), p, None, p.parent().map(|d| d.to_path_buf()));
}
pub fn terminal(dir: &Path) {
    let quoted = format!("-d \"{}\"", dir.display().to_string().trim_end_matches('\\'));
    let wt = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Microsoft\\WindowsApps\\wt.exe"));
    match wt.filter(|w| std::fs::symlink_metadata(w).is_ok()) {
        Some(w) => shell(None, &w, Some(quoted), None),
        None => shell(None, Path::new("powershell.exe"), None, Some(dir.to_path_buf())),
    }
}
pub fn open_with(p: &Path) {
    let p = HSTRING::from(p.as_os_str());
    std::thread::spawn(move || unsafe {
        let _com = Com::new();
        let info = OPENASINFO { pcszFile: PCWSTR(p.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC };
        let _ = SHOpenWithDialog(None, &info);
    });
}
/// Windows' own Properties window.
pub fn properties(p: &Path) {
    let p = HSTRING::from(p.as_os_str());
    std::thread::spawn(move || unsafe {
        let _com = Com::new();
        let _ = SHObjectProperties(None, SHOP_FILEPATH, &p, None);
        pump(1500);
    });
}
/// Where a shortcut leads.
pub fn shortcut(p: &Path) -> Option<PathBuf> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(p.as_os_str()), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        l.GetPath(&mut b, std::ptr::null_mut(), 0).ok()?;
        let s = String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]);
        (!s.is_empty()).then(|| PathBuf::from(s))
    }
}

/// Keeps this thread's windows alive for as long as there are any.
fn pump(least: u64) {
    use windows::Win32::System::Threading::GetCurrentThreadId;
    unsafe extern "system" fn seen(h: HWND, l: LPARAM) -> windows::core::BOOL {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                *(l.0 as *mut bool) = true;
            }
        }
        true.into()
    }
    let t = std::time::Instant::now();
    loop {
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            let mut any = false;
            let _ = EnumThreadWindows(GetCurrentThreadId(), Some(seen), LPARAM(&mut any as *mut bool as isize));
            if !any && t.elapsed().as_millis() as u64 > least {
                return;
            }
            MsgWaitForMultipleObjects(None, false, 100, QS_ALLINPUT);
        }
    }
}

thread_local!(static MENU: RefCell<Option<IContextMenu>> = const { RefCell::new(None) });
unsafe extern "system" fn menu_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if matches!(m, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
        // "Send to" and "Open with" fill themselves in through these
        let c = MENU.with(|c| c.borrow().clone());
        if let Some(c) = c {
            let mut r = LRESULT(0);
            unsafe {
                if let Ok(c) = c.cast::<IContextMenu3>() {
                    let _ = c.HandleMenuMsg2(m, w, l, Some(&mut r));
                    return r;
                } else if let Ok(c) = c.cast::<IContextMenu2>() {
                    let _ = c.HandleMenuMsg(m, w, l);
                    return r;
                }
            }
        }
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}
/// The full Windows menu with every program's own entries, on its own thread so a slow one cannot freeze Stow.
pub fn windows_menu(paths: Vec<PathBuf>, done: impl FnOnce() + Send + 'static) {
    static CLASS: Mutex<bool> = Mutex::new(false);
    std::thread::spawn(move || unsafe {
        let _com = Com::new();
        let class = w!("StowMenu");
        {
            let mut c = CLASS.lock().unwrap();
            if !*c {
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(menu_proc), lpszClassName: class, ..Default::default() });
                *c = true;
            }
        }
        let run = || -> Result<()> {
            let mut at = POINT::default();
            GetCursorPos(&mut at)?;
            let h = CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("Stow"), WS_POPUP, at.x, at.y, 1, 1, None, None, None, None)?;
            let _ = ShowWindow(h, SW_SHOW);
            let _ = SetForegroundWindow(h);
            let c: IContextMenu = array(&paths)?.BindToHandler(None, &BHID_SFUIObject)?;
            let menu = CreatePopupMenu()?;
            c.QueryContextMenu(menu, 0, 1, 0x7fff, CMF_NORMAL | CMF_EXPLORE).ok()?;
            MENU.with(|m| *m.borrow_mut() = Some(c.clone()));
            let id = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, h, None).0;
            MENU.with(|m| *m.borrow_mut() = None);
            let _ = ShowWindow(h, SW_HIDE);
            if id > 0 {
                let i = CMINVOKECOMMANDINFO { cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32, hwnd: h, lpVerb: windows::core::PCSTR((id - 1) as usize as *const u8), nShow: SW_SHOWNORMAL.0, ..Default::default() };
                c.InvokeCommand(&i)?;
                pump(4000);
            }
            let _ = DestroyMenu(menu);
            let _ = DestroyWindow(h);
            Ok(())
        };
        let _ = run();
        done();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scratch(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("stow-ops-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        long(&d)
    }
    #[test]
    fn short_names_can_be_undone() {
        let d = scratch("a rather long name");
        std::fs::create_dir(d.join("to")).unwrap();
        std::fs::write(d.join("note.txt"), "keep me").unwrap();
        let mut b = [0u16; 600];
        let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(&wide(&d), Some(&mut b)) } as usize;
        // some drives keep no short names: then this is the plain case
        let short = PathBuf::from(String::from_utf16_lossy(&b[..n]));
        eprintln!("short name used: {}", short != d);
        let m = go(Job::Move { from: vec![short.join("note.txt")], to: short.join("to"), clash: Clash::KeepBoth });
        assert_eq!(m.made.len(), 1, "{m:?} from {short:?}");
        go(m.undo.unwrap().job());
        assert_eq!(text(d.join("note.txt")), "keep me");
        std::fs::remove_dir_all(d).unwrap();
    }
    fn go(j: Job) -> Outcome {
        let _c = Com::new();
        let o = run(j, 0, &Arc::new(Progress::default()));
        assert_eq!(o.trouble, None, "{o:?}");
        o
    }
    fn text(p: impl AsRef<Path>) -> String {
        std::fs::read_to_string(p).unwrap()
    }
    #[test]
    fn copy_move_undo() {
        let d = scratch("cmu");
        std::fs::create_dir_all(d.join("to/sub")).unwrap();
        std::fs::create_dir_all(d.join("dir/deep")).unwrap();
        std::fs::write(d.join("dir/deep/x.txt"), "x").unwrap();
        std::fs::write(d.join("a \u{e9}.txt"), "one").unwrap();
        let o = go(Job::Copy { from: vec![d.join("a \u{e9}.txt"), d.join("dir")], to: d.join("to"), clash: Clash::KeepBoth });
        assert_eq!(o.made.len(), 2, "{o:?}");
        assert_eq!(text(d.join("to/dir/deep/x.txt")), "x");
        // again: keeps both
        let o2 = go(Job::Copy { from: vec![d.join("a \u{e9}.txt")], to: d.join("to"), clash: Clash::KeepBoth });
        assert_ne!(o2.made[0], o.made[0]);
        // undo of a copy removes only the copies
        go(o2.undo.unwrap().job());
        assert!(d.join("to/a \u{e9}.txt").exists() && d.join("a \u{e9}.txt").exists());
        // a move and back
        let m = go(Job::Move { from: vec![d.join("dir")], to: d.join("to/sub"), clash: Clash::KeepBoth });
        assert!(!d.join("dir").exists() && d.join("to/sub/dir/deep/x.txt").exists());
        go(m.undo.unwrap().job());
        assert_eq!(text(d.join("dir/deep/x.txt")), "x");
        // replacing really replaces, and offers no false undo
        std::fs::write(d.join("a \u{e9}.txt"), "two").unwrap();
        let r = go(Job::Copy { from: vec![d.join("a \u{e9}.txt")], to: d.join("to"), clash: Clash::Replace });
        assert_eq!(text(d.join("to/a \u{e9}.txt")), "two");
        assert!(r.undo.is_none());
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn placing_never_overwrites() {
        let d = scratch("place");
        for n in ["a.txt", "b.txt", "c.txt"] {
            std::fs::write(d.join(n), n).unwrap();
        }
        let o = go(Job::Place { pairs: vec![(d.join("a.txt"), d.join("new/z.txt")), (d.join("b.txt"), d.join("new/z.txt")), (d.join("c.txt"), d.join("C.txt"))], said: String::new(), sweep: vec![] });
        assert_eq!(o.made.len(), 3, "{o:?}");
        assert_eq!((text(d.join("new/z.txt")), text(d.join("new/z (2).txt"))), ("a.txt".into(), "b.txt".into()));
        assert!(std::fs::read_dir(&d).unwrap().flatten().any(|f| f.file_name() == "C.txt"));
        go(o.undo.unwrap().job());
        assert_eq!((text(d.join("a.txt")), text(d.join("b.txt"))), ("a.txt".into(), "b.txt".into()));
        assert!(!d.join("new").exists(), "the folder made for them goes too");
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn bin_round_trip() {
        let d = scratch("bin");
        std::fs::create_dir(d.join("folder")).unwrap();
        std::fs::write(d.join("folder/in.txt"), "in").unwrap();
        std::fs::write(d.join("note.txt"), "keep me").unwrap();
        let o = go(Job::Recycle(vec![d.join("note.txt"), d.join("folder")]));
        assert!(!d.join("note.txt").exists() && !d.join("folder").exists());
        let b = bin();
        assert!(b.iter().any(|e| Path::new(&e.note) == d.join("note.txt") && e.size == 7), "not listed");
        let Some(Undo::Restore(v)) = &o.undo else { panic!("{o:?}") };
        assert_eq!(v.len(), 2);
        go(o.undo.unwrap().job());
        assert_eq!((text(d.join("note.txt")), text(d.join("folder/in.txt"))), ("keep me".into(), "in".into()));
        assert!(!bin().iter().any(|e| Path::new(&e.note).starts_with(&d)));
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn zip_and_back() {
        let d = scratch("zip");
        std::fs::create_dir(d.join("pack")).unwrap();
        std::fs::write(d.join("pack/-odd name.txt"), "z").unwrap();
        go(Job::Zip { from: vec![d.join("pack")], to: d.join("pack.zip") });
        assert!(peek_archive(&d.join("pack.zip")).iter().any(|n| n.contains("odd name")));
        std::fs::remove_dir_all(d.join("pack")).unwrap();
        go(Job::Extract(vec![d.join("pack.zip")]));
        assert_eq!(text(d.join("pack/-odd name.txt")), "z");
        std::fs::write(d.join("broken.zip"), "nope").unwrap();
        let o = run(Job::Extract(vec![d.join("broken.zip")]), 0, &Arc::new(Progress::default()));
        assert!(o.trouble.is_some() && !d.join("broken").exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
