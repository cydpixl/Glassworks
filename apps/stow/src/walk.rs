//! Reading many folders at once: search, the shelves, folder sizes and the space map.
use crate::files::{Entry, Kind, Local, count, ext, local, now, unix};
use std::collections::HashMap;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};

pub type Stop = Arc<AtomicBool>;
type Found = (std::ffi::OsString, std::fs::Metadata);

/// Visits every folder below `roots` with a handful of threads. `each` gets a folder and what is in it, and
/// returns the subfolders worth entering. Links are never followed, so nothing is counted twice.
pub fn walk<T: Send>(roots: Vec<(PathBuf, T)>, stop: &Stop, each: impl Fn(&Path, &T, Vec<Found>) -> Vec<(PathBuf, T)> + Sync) {
    let left = AtomicUsize::new(roots.len());
    let queue = Mutex::new(roots);
    let bell = Condvar::new();
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(4, 16);
    std::thread::scope(|s| {
        for _ in 0..n {
            s.spawn(|| {
                loop {
                    let (dir, tag) = {
                        let mut q = queue.lock().unwrap();
                        loop {
                            if stop.load(Relaxed) || left.load(Relaxed) == 0 {
                                bell.notify_all();
                                return;
                            }
                            match q.pop() {
                                Some(d) => break d,
                                None => q = bell.wait_timeout(q, std::time::Duration::from_millis(60)).unwrap().0,
                            }
                        }
                    };
                    let list: Vec<Found> = std::fs::read_dir(&dir).map(|r| r.flatten().filter_map(|e| Some((e.file_name(), e.metadata().ok()?))).collect()).unwrap_or_default();
                    let more = each(&dir, &tag, list);
                    if !more.is_empty() {
                        left.fetch_add(more.len(), Relaxed);
                        queue.lock().unwrap().extend(more);
                        bell.notify_all();
                    }
                    if left.fetch_sub(1, Relaxed) == 1 {
                        bell.notify_all();
                    }
                }
            });
        }
    });
}
pub fn is_link(m: &std::fs::Metadata) -> bool {
    m.file_type().is_symlink()
}
/// Machine-made folders nobody browses.
#[rustfmt::skip]
pub fn dull(name: &str) -> bool {
    matches!(name, "node_modules" | "target" | "__pycache__" | "venv" | "site-packages" | "AppData" | "$Recycle.Bin" | "$RECYCLE.BIN" | "System Volume Information" | "WinSxS" | "Library" | "Intermediate" | "DerivedDataCache" | "obj") || name.starts_with('.')
}

// ------------------------------------------------------------ search

/// "big videos from last week .mkv" and the like, understood without any syntax.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub words: Vec<String>,
    pub kind: Option<Kind>,
    pub ext: Option<String>,
    pub min: u64,
    pub max: u64,
    /// calendar days ago: from, to
    pub days: Option<(i64, i64)>,
    pub year: Option<i32>,
    /// what was understood, in words
    pub said: Vec<String>,
}
fn bytes(t: &str) -> Option<u64> {
    let k = t.find(|c: char| c.is_alphabetic())?;
    let v: f64 = t[..k].parse().ok()?;
    let unit = match &t[k..] {
        "kb" | "k" => 1024.0,
        "mb" | "m" => 1048576.0,
        "gb" | "g" => 1073741824.0,
        _ => return None,
    };
    Some((v * unit) as u64)
}
impl Query {
    pub fn parse(s: &str) -> Query {
        let mut q = Query { max: u64::MAX, ..Default::default() };
        let low = s.to_lowercase();
        let w: Vec<&str> = low.split_whitespace().collect();
        let n = local(now());
        let (dow, dom) = (n.dow as i64, n.d as i64);
        let mut i = 0;
        while i < w.len() {
            let (x, y) = (w[i], w.get(i + 1).copied().unwrap_or(""));
            i += 1;
            let days = match (x, y) {
                ("today", _) => Some((0, 0, "Today", 0)),
                ("yesterday", _) => Some((1, 1, "Yesterday", 0)),
                ("this", "week") => Some((0, dow, "This week", 1)),
                ("last", "week") => Some((dow + 1, dow + 7, "Last week", 1)),
                ("this", "month") => Some((0, dom - 1, "This month", 1)),
                ("last", "month") => Some((dom, dom + 30, "Last month", 1)),
                _ => None,
            };
            if let Some((a, b, t, skip)) = days {
                q.days = Some((a, b));
                q.said.push(t.into());
                i += skip;
                continue;
            }
            if matches!(x, "from" | "in") && matches!(y, "today" | "yesterday" | "this" | "last") {
                continue;
            }
            let least = match x {
                "big" | "large" if w.len() > 1 => Some(100 << 20),
                "huge" if w.len() > 1 => Some(1 << 30),
                _ => x.strip_prefix('>').and_then(bytes),
            };
            if let Some(b) = least {
                q.min = b;
                q.said.push(format!("Over {}", crate::files::size(b)));
                continue;
            }
            if let Some(b) = x.strip_prefix('<').and_then(bytes) {
                q.max = b;
                q.said.push(format!("Under {}", crate::files::size(b)));
                continue;
            }
            let kind = match x {
                "photos" | "pictures" | "images" | "screenshots" => Some(Kind::Photo),
                "videos" | "movies" | "clips" => Some(Kind::Video),
                "songs" | "music" => Some(Kind::Music),
                "documents" | "docs" | "pdfs" => Some(Kind::Doc),
                "archives" | "zips" => Some(Kind::Archive),
                "apps" | "installers" => Some(Kind::App),
                "folders" => Some(Kind::Folder),
                "fonts" => Some(Kind::Font),
                _ => None,
            };
            if let Some(k) = kind.filter(|_| q.kind.is_none()) {
                q.kind = Some(k);
                q.said.push(k.plural().into());
                match x {
                    "pdfs" => q.ext = Some("pdf".into()),
                    "screenshots" => q.words.push("screen".into()),
                    _ => {}
                }
            } else if x.len() > 1 && x.starts_with('.') && x[1..].chars().all(|c| c.is_alphanumeric()) {
                q.ext = Some(x[1..].into());
                q.said.push(x[1..].to_uppercase());
            } else if w.len() > 1 && x.len() == 4 && x.parse::<i32>().is_ok_and(|y| (1990..=n.y).contains(&y)) {
                q.year = x.parse().ok();
                q.said.push(x.into());
            } else {
                q.words.push(x.into());
            }
        }
        q
    }
    pub fn empty(&self) -> bool {
        self.words.is_empty() && self.said.is_empty()
    }
    pub fn hit(&self, name: &str, dir: bool, size: u64, modified: impl Fn() -> i64, today: Local) -> bool {
        let e = ext(name);
        if let Some(k) = self.kind
            && k != (if dir { Kind::Folder } else { Kind::of(&e) })
        {
            return false;
        }
        if self.ext.as_ref().is_some_and(|x| *x != e || dir) || (self.min > 0 || self.max < u64::MAX) && (dir || size < self.min || size > self.max) {
            return false;
        }
        if !self.words.is_empty() {
            let low = name.to_lowercase();
            if !self.words.iter().all(|w| low.contains(w.as_str())) {
                return false;
            }
        }
        if self.days.is_some() || self.year.is_some() {
            let l = local(modified());
            let d = today.day() - l.day();
            if self.days.is_some_and(|(a, b)| d < a || d > b) || self.year.is_some_and(|y| y != l.y) {
                return false;
            }
        }
        true
    }
}
pub const MOST: usize = 5000;
/// Looks through `roots`, handing over finds as they come.
pub fn search(roots: Vec<PathBuf>, q: Query, deep: bool, clean: bool, stop: Stop, found: impl Fn(Vec<Entry>) + Sync) {
    let n = AtomicUsize::new(0);
    let today = local(now());
    walk(roots.into_iter().map(|r| (r, ())).collect(), &stop, |dir, _, list| {
        let (mut got, mut more) = (vec![], vec![]);
        for (name, m) in list {
            let s = name.to_string_lossy();
            let hit = q.hit(&s, m.is_dir(), m.len(), || unix(m.last_write_time().max(m.creation_time())), today);
            if hit && m.file_attributes() & 4 == 0 {
                got.push(Entry::new(dir.join(&name), &m, clean));
            }
            if m.is_dir() && !is_link(&m) && (deep || !dull(&s)) {
                more.push((dir.join(&name), ()));
            }
        }
        if !got.is_empty() {
            if n.fetch_add(got.len(), Relaxed) > MOST {
                stop.store(true, Relaxed);
            }
            found(got);
        }
        more
    });
}

// ------------------------------------------------------------ shelves

#[rustfmt::skip]
fn is_project(list: &[Found]) -> bool {
    list.iter().any(|(n, _)| {
        let n = n.to_string_lossy();
        matches!(&*n, ".git" | "Cargo.toml" | "package.json" | "project.godot" | "pyproject.toml" | "go.mod" | "CMakeLists.txt" | "default.project.json") || n.ends_with(".uproject") || n.ends_with(".sln") || n.ends_with(".uefnproject")
    })
}
#[derive(Default, Clone)]
pub struct Library {
    pub files: Vec<Entry>,
    pub projects: Vec<Entry>,
}
/// Folders that hold a program's parts and not a person's files.
fn machine(name: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with("library") && n.contains('.') || n.ends_with(".lrdata") || n.contains("cache") || matches!(&*n, "assets" | "textures" | "thumbs" | "thumbnails" | "site" | "public" | "static" | "dist" | "build" | "work" | "tmp" | "temp" | "savegames" | "saves" | "saved" | "emoji" | "icons" | "sprites" | "skins" | "social club" | "intermediate" | "binaries")
}
/// Everything in the personal folders that belongs on a shelf. Insides of projects are left out, and so is what
/// lies deep under Documents or Downloads: thousands of textures and icons are not somebody's photos.
/// Search still finds all of it.
pub fn library(roots: Vec<PathBuf>, clean: bool, stop: Stop) -> Library {
    let out = Mutex::new(Library::default());
    let tops = roots.clone();
    let start = roots.into_iter().map(|r| {
        // music goes artist, album, disc; pictures go year, month, trip
        let media = matches!(r.file_name().map(|n| n.to_string_lossy().to_lowercase()).as_deref(), Some("pictures" | "music" | "videos" | "camera roll"));
        (r, if media { 0u8 } else { 8 })
    });
    walk(start.collect(), &stop, |dir, depth, list| {
        if !tops.iter().any(|t| t == dir) && is_project(&list) {
            if let Some(e) = Entry::at(dir, clean) {
                out.lock().unwrap().projects.push(e);
            }
            return vec![];
        }
        let (mut got, mut more) = (vec![], vec![]);
        for (name, m) in list {
            let s = name.to_string_lossy();
            if m.file_attributes() & 0x6 != 0 {
                continue;
            }
            if m.is_dir() {
                if !is_link(&m) && !dull(&s) && !machine(&s) && *depth < 12 {
                    more.push((dir.join(&name), depth + 1));
                }
            } else if !matches!(Kind::of(&ext(&s)), Kind::Other | Kind::Code) && !(m.len() < 6000 && Kind::of(&ext(&s)) == Kind::Photo) {
                got.push(Entry::new(dir.join(&name), &m, clean));
            }
        }
        if !got.is_empty() {
            out.lock().unwrap().files.extend(got);
        }
        more
    });
    let mut l = out.into_inner().unwrap();
    l.files.sort_by_key(|e| -e.arrived());
    l.projects.sort_by_key(|e| -e.modified);
    l
}
/// Kept between runs, so the shelves are full the moment the window opens.
pub fn save(l: &Library, to: &Path) {
    let s: String = l.files.iter().chain(&l.projects).map(|e| format!("{}\t{}\t{}\t{}\t{}\t{}\n", e.dir as u8, e.size, e.modified, e.created, e.attrs, e.path.display())).collect();
    let tmp = to.with_extension("new");
    if std::fs::write(&tmp, s).is_ok() {
        let _ = std::fs::rename(&tmp, to);
    }
}
pub fn load(from: &Path, clean: bool) -> Library {
    let mut l = Library::default();
    for line in std::fs::read_to_string(from).unwrap_or_default().lines() {
        let f: Vec<&str> = line.splitn(6, '\t').collect();
        if f.len() < 6 {
            continue;
        }
        let path = PathBuf::from(f[5]);
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let dir = f[0] == "1";
        let kind = if dir { Kind::Folder } else { Kind::of(&ext(&name)) };
        let modified = f[2].parse().unwrap_or(0);
        let nice = if clean { crate::files::nice_name(&name, kind, modified) } else { name.clone() };
        let e = Entry { name, path, dir, size: f[1].parse().unwrap_or(0), modified, created: f[3].parse().unwrap_or(0), attrs: f[4].parse().unwrap_or(0), kind, nice, note: String::new() };
        if dir { l.projects.push(e) } else { l.files.push(e) }
    }
    l
}
/// How much each kind of file adds up to.
pub fn totals(l: &Library) -> HashMap<Kind, (usize, u64)> {
    let mut t: HashMap<Kind, (usize, u64)> = HashMap::new();
    for e in &l.files {
        let x = t.entry(e.kind).or_default();
        x.0 += 1;
        x.1 += e.size;
    }
    t
}

// ------------------------------------------------------------ sizes

/// Total bytes, files and folders below some paths.
pub fn measure(paths: Vec<PathBuf>, stop: Stop) -> (u64, usize, usize) {
    let (b, f, d) = (AtomicU64::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let mut dirs = vec![];
    for p in paths {
        match std::fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() && !is_link(&m) => dirs.push((p, ())),
            Ok(m) => {
                b.fetch_add(m.len(), Relaxed);
                f.fetch_add(1, Relaxed);
            }
            _ => {}
        }
    }
    walk(dirs, &stop, |dir, _, list| {
        let mut more = vec![];
        for (n, m) in list {
            if m.is_dir() {
                d.fetch_add(1, Relaxed);
                if !is_link(&m) {
                    more.push((dir.join(n), ()));
                }
            } else {
                b.fetch_add(m.len(), Relaxed);
                f.fetch_add(1, Relaxed);
            }
        }
        more
    });
    (b.into_inner(), f.into_inner(), d.into_inner())
}
pub fn describe(files: usize, folders: usize) -> String {
    let mut s = vec![];
    if files > 0 {
        s.push(count(files, "file"));
    }
    if folders > 0 {
        s.push(count(folders, "folder"));
    }
    if s.is_empty() { "Empty".into() } else { s.join(", ") }
}

/// One folder in the space map. Children are other nodes; large files are kept by name, the rest as a sum.
#[derive(Default)]
pub struct Node {
    pub name: String,
    pub up: usize,
    pub size: u64,
    pub files: usize,
    pub kids: Vec<usize>,
    pub big: Vec<(String, u64)>,
}
#[derive(Default)]
pub struct Map {
    pub root: PathBuf,
    pub nodes: Vec<Node>,
}
impl Map {
    pub fn path(&self, mut i: usize) -> PathBuf {
        let mut parts = vec![];
        while i != 0 {
            parts.push(&self.nodes[i].name);
            i = self.nodes[i].up;
        }
        parts.iter().rev().fold(self.root.clone(), |p, n| p.join(n))
    }
}
#[derive(Default)]
pub struct Tally {
    pub files: AtomicUsize,
    pub bytes: AtomicU64,
}
pub fn map(root: PathBuf, tally: &Tally, stop: &Stop) -> Map {
    let nodes = Mutex::new(vec![Node { name: root.to_string_lossy().into_owned(), ..Default::default() }]);
    walk(vec![(root.clone(), 0usize)], stop, |dir, me, list| {
        let (mut own, mut files, mut big, mut subs) = (0u64, 0usize, vec![], vec![]);
        for (n, m) in list {
            let s = n.to_string_lossy().into_owned();
            if m.is_dir() {
                if !is_link(&m) {
                    subs.push(s);
                }
            } else if m.file_attributes() & crate::files::CLOUD == 0 {
                // files that only live in the cloud take no room here
                own += m.len();
                files += 1;
                if m.len() > 4 << 20 {
                    big.push((s, m.len()));
                }
            }
        }
        tally.files.fetch_add(files, Relaxed);
        tally.bytes.fetch_add(own, Relaxed);
        big.sort_by_key(|b| std::cmp::Reverse(b.1));
        big.truncate(60);
        let mut v = nodes.lock().unwrap();
        let at = v.len();
        v.extend(subs.iter().map(|s| Node { name: s.clone(), up: *me, ..Default::default() }));
        let k = &mut v[*me];
        (k.size, k.files, k.big, k.kids) = (own, files, big, (at..at + subs.len()).collect());
        drop(v);
        subs.into_iter().enumerate().map(|(i, s)| (dir.join(s), at + i)).collect()
    });
    let mut nodes = nodes.into_inner().unwrap();
    // children always come after their parent
    for i in (1..nodes.len()).rev() {
        let (s, f, u) = (nodes[i].size, nodes[i].files, nodes[i].up);
        nodes[u].size += s;
        nodes[u].files += f;
    }
    for i in 0..nodes.len() {
        let mut k = std::mem::take(&mut nodes[i].kids);
        k.sort_by_key(|c| std::cmp::Reverse(nodes[*c].size));
        nodes[i].kids = k;
    }
    Map { root, nodes }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query() {
        let q = Query::parse("big videos from last week drake");
        assert_eq!((q.kind, q.min, q.words.clone()), (Some(Kind::Video), 100 << 20, vec!["drake".to_string()]));
        assert!(q.days.is_some());
        assert_eq!(Query::parse(">2gb .iso").min, 2 << 30);
        assert_eq!(Query::parse("invoice 2024").year, Some(2024));
        assert_eq!(Query::parse("2024").words, ["2024"]);
        let t = local(now());
        assert!(Query::parse("report pdfs").hit("My Report.PDF", false, 1, || 0, t));
        assert!(!Query::parse("report pdfs").hit("report.txt", false, 1, || 0, t));
    }
    #[test]
    fn walking() {
        let d = std::env::temp_dir().join(format!("stow-walk-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("a/b/x.txt"), b"12345").unwrap();
        std::fs::write(d.join("y.txt"), b"123").unwrap();
        assert_eq!(measure(vec![d.clone()], Stop::default()), (8, 2, 2));
        let m = map(d.clone(), &Tally::default(), &Stop::default());
        assert_eq!((m.nodes[0].size, m.nodes[0].files, m.nodes.len()), (8, 2, 3));
        assert_eq!(m.path(m.nodes[1].kids[0]), d.join("a").join("b"));
        let n = Mutex::new(vec![]);
        search(vec![d.clone()], Query::parse("x"), true, false, Stop::default(), |f| n.lock().unwrap().extend(f));
        assert_eq!(n.into_inner().unwrap().iter().filter(|e| e.name == "x.txt").count(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }
}
