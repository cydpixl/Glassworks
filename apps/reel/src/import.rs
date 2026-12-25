//! Fills the library. A scan puts everything on its shelf straight away from file names alone;
//! two or three workers then read each file, and two more fetch covers and details.
use crate::app::{Job, News};
use crate::db::{Db, Item, now};
use eframe::egui::Context;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// Windows' own Downloads, Videos and Music folders, wherever they have been moved to.
pub fn home_folders() -> Vec<String> {
    let k = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders");
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    [("{374DE290-123F-4565-9164-39C4925E467B}", "Downloads"), ("My Video", "Videos"), ("My Music", "Music")]
        .iter()
        .map(|(id, name)| k.as_ref().ok().and_then(|k| k.get_value::<String, _>(id).ok()).filter(|s| !s.is_empty()).unwrap_or(format!("{home}\\{name}")))
        .filter(|d| Path::new(d).is_dir())
        .collect()
}
/// A program's own folder: the sounds and clips in it are parts, not things to watch.
fn is_project(names: &[String]) -> bool {
    const SIGNS: [&str; 12] = [".git", "package.json", "cargo.toml", "node_modules", "project.godot", "cmakelists.txt", "pyproject.toml", "projectsettings", "go.mod", ".venv", "build.gradle", "makefile"];
    names.iter().any(|n| SIGNS.contains(&n.as_str()) || n.ends_with(".uproject") || n.ends_with(".sln") || n.ends_with(".sfz"))
}
/// Kept in the cloud only: reading it would download it.
fn in_cloud(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & (0x0040_0000 | 0x0004_0000 | 0x1000) != 0
}
struct Found {
    path: PathBuf,
    size: u64,
    born: i64,
}
fn walk(d: &Path, depth: usize, top: bool, out: &mut Vec<Found>) {
    let list: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().collect();
    let names: Vec<String> = list.iter().map(|e| e.file_name().to_string_lossy().to_lowercase()).collect();
    if !top && is_project(&names) {
        return;
    }
    for (e, n) in list.iter().zip(&names) {
        let (p, Ok(m)) = (e.path(), e.metadata()) else { continue };
        if m.is_dir() {
            if depth > 0 && !n.starts_with(['.', '$']) && !n.ends_with(".app") {
                walk(&p, depth - 1, false, out);
            }
        } else if m.len() > 20_000 && !in_cloud(&m) && crate::probe::looks_like_media(&p) {
            let born = m.created().or(m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(now());
            out.push(Found { path: p, size: m.len(), born: born.min(now()) });
        }
    }
}
/// Good enough to show while the file itself is still waiting to be read.
fn sketch(f: &Found) -> Option<Item> {
    let audio = crate::probe::is_audio(&f.path);
    let e = crate::probe::ext(&f.path);
    // short sounds are usually samples; those wait until their length is known
    if audio && f.size < if matches!(e.as_str(), "wav" | "aif" | "aiff" | "flac") { 9_000_000 } else { 1_200_000 } || matches!(e.as_str(), "webm" | "ogg") {
        return None;
    }
    let long = if f.size > 600_000_000 { 6000.0 } else { 60.0 };
    let mut i = crate::identify::offline(&f.path, &crate::identify::origin(&f.path), &Default::default(), long, !audio);
    (i.duration, i.size, i.added_at) = (0.0, f.size as i64, f.born);
    Some(i)
}
/// A sound effect or an instrument sample rather than a song.
pub fn is_sample(i: &Item) -> bool {
    i.kind == "song" && i.duration < 45.0 && i.artist.is_empty() && i.album.is_empty()
}

/// Whether a file on the disk is the one an entry remembers: 3 certain, 2 renamed, 1 the same name at another size.
fn alike(i: &Item, name: &str, size: u64) -> u8 {
    let old = Path::new(&i.path);
    let named = old.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name));
    let sized = i.size > 0 && i.size as u64 == size;
    match (named, sized) {
        (true, true) => 3,
        (false, true) if size > 1_000_000 && crate::probe::ext(old) == crate::probe::ext(Path::new(name)) => 2,
        (true, false) => 1,
        _ => 0,
    }
}
/// Gone from where it was, while the drive it was on is still here.
pub fn is_lost(p: &str) -> bool {
    let p = Path::new(p);
    !p.as_os_str().is_empty() && !p.exists() && p.ancestors().last().is_some_and(|r| r.exists())
}
/// Entries whose file has moved, matched to what the scan came across.
fn heal(db: &Db, list: &[Found]) -> usize {
    let mut n = 0;
    for i in db.all().iter().filter(|i| is_lost(&i.path)) {
        let best = list.iter().map(|f| (alike(i, &f.path.file_name().unwrap_or_default().to_string_lossy(), f.size), f)).max_by_key(|x| x.0).filter(|x| x.0 >= 2);
        if let Some((_, f)) = best {
            db.rehome(i.id, &f.path.to_string_lossy());
            n += 1;
        }
    }
    n
}
/// Looks everywhere a person would put a film, near places first. Answers with `News::Moved`.
pub fn seek(ctx: Context, i: Item, news: Sender<News>) {
    std::thread::spawn(move || {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let mut places: Vec<(PathBuf, usize)> = vec![];
        let old = PathBuf::from(&i.path);
        places.extend(old.ancestors().skip(1).take(2).filter(|a| a.parent().is_some()).map(|a| (a.to_path_buf(), 4)));
        places.extend(home_folders().into_iter().map(|d| (d.into(), 8)));
        if let Ok(db) = Db::open() {
            let s = db.settings();
            places.extend(s.folders.into_iter().chain(s.watch).chain([s.tidy_root]).map(|d| (d.into(), 8)));
        }
        places.extend(["Desktop", "Documents", "Pictures", "OneDrive"].map(|d| (Path::new(&home).join(d), 8)));
        places.push((home.into(), 6));
        // then the drives themselves; never the network, which may be asleep
        for l in b'C'..=b'Z' {
            let root = format!("{}:\\", l as char);
            let kind = unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(crate::system::wide(&root).as_ptr()) };
            if matches!(kind, 2 | 3) {
                places.push((root.into(), 7));
            }
        }
        let mut seen = HashSet::new();
        let mut best = (0u8, PathBuf::new());
        let end = std::time::Instant::now() + std::time::Duration::from_secs(40);
        for (d, depth) in places {
            hunt(&d, depth, &i, &mut seen, &mut best, end);
            if best.0 >= 2 {
                break;
            }
        }
        let _ = news.send(News::Moved(i.path.clone(), (best.0 > 0).then(|| best.1.to_string_lossy().into_owned())));
        ctx.request_repaint();
    });
}
fn hunt(d: &Path, depth: usize, i: &Item, seen: &mut HashSet<PathBuf>, best: &mut (u8, PathBuf), end: std::time::Instant) {
    const NOT: [&str; 8] = ["windows", "program files", "program files (x86)", "programdata", "appdata", "node_modules", "$recycle.bin", "system volume information"];
    if best.0 == 3 || std::time::Instant::now() > end || !seen.insert(d.to_path_buf()) {
        return;
    }
    let mut dirs = vec![];
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let Ok(t) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if t.is_dir() {
            if depth > 0 && !name.starts_with('.') && !NOT.contains(&name.to_lowercase().as_str()) {
                dirs.push(e.path());
            }
        } else if crate::probe::is_media(Path::new(&name)) {
            let k = alike(i, &name, e.metadata().map(|m| m.len()).unwrap_or(0));
            if k > best.0 {
                *best = (k, e.path());
            }
        }
    }
    dirs.iter().for_each(|s| hunt(s, depth - 1, i, seen, best, end));
}

pub fn scan(ctx: Context, dirs: Vec<PathBuf>, jobs: Sender<Job>, news: Sender<News>) {
    std::thread::spawn(move || {
        let Ok(db) = Db::open() else { return };
        let mut list = vec![];
        for d in &dirs {
            walk(&std::path::absolute(d).unwrap_or(d.clone()), 8, true, &mut list);
        }
        if heal(&db, &list) > 0 {
            let _ = news.send(News::Quiet);
        }
        // a name with no length yet is a sketch from a run that was cut short
        let known: HashSet<String> = db.all().into_iter().filter(|i| i.duration > 0.0 || !i.codec.is_empty()).map(|i| i.path.to_lowercase()).collect();
        let skip = db.skipped();
        let mut seen = HashSet::new();
        list.retain(|f| {
            let p = f.path.to_string_lossy();
            let k = p.to_lowercase();
            !known.contains(&k) && skip.get(&k) != Some(&(f.size as i64)) && !db.is_ignored(&p) && seen.insert(k)
        });
        // films and clips first: they have the pictures. Then newest first.
        list.sort_by_key(|f| (crate::probe::is_audio(&f.path), -f.born));
        db.batch(|db| list.iter().filter_map(sketch).for_each(|i| drop(db.put(&i))));
        let _ = news.send(News::Found(list.len()));
        ctx.request_repaint();
        for f in list {
            let _ = jobs.send(Job::Path(f.path, Some(f.born)));
        }
    });
}

/// Would the internet have anything to add?
fn curious(i: &Item) -> bool {
    match i.kind.as_str() {
        "song" => i.thumb.is_empty() || i.album.is_empty() || i.artist.is_empty(),
        "movie" | "episode" | "clip" => true,
        _ => false,
    }
}

pub fn workers(ctx: Context) -> (Sender<Job>, Sender<News>, Receiver<News>) {
    let (tx, jobs) = channel::<Job>();
    let (done, news) = channel();
    let (ask, asks) = channel::<Job>();
    let (jobs, asks) = (Arc::new(Mutex::new(jobs)), Arc::new(Mutex::new(asks)));
    for _ in 0..2 {
        let (asks, done, ctx) = (asks.clone(), done.clone(), ctx.clone());
        std::thread::spawn(move || {
            let Ok(db) = Db::open() else { return };
            loop {
                let Ok(j) = asks.lock().unwrap().recv() else { return };
                let n = match j {
                    Job::Look(mut i) => {
                        if crate::identify::online(&mut i) {
                            let _ = db.put(&i);
                        }
                        News::Added(i.headline())
                    }
                    Job::Again(mut i) => {
                        let ok = crate::identify::online(&mut i);
                        let _ = db.put(&i);
                        News::Updated(if ok { format!("Found it: {}", i.headline()) } else { "Nothing matched that name. Your details were saved.".into() })
                    }
                    // newer pictures for something already here; names stay as they are
                    Job::Art(mut i) => {
                        let mut j = i.clone();
                        let ok = crate::identify::online(&mut j);
                        if i.kind == "song" {
                            if ok {
                                let _ = db.put(&j);
                            }
                            db.set_kv(&format!("art2:{}", i.id), "1");
                        } else if ok {
                            (i.poster, i.backdrop, i.thumb) = (j.poster, j.backdrop, j.thumb);
                            let _ = db.put(&i);
                            db.set_kv(&format!("art2:{}", i.id), "1");
                        }
                        News::Quiet
                    }
                    Job::Path(..) => continue,
                };
                if done.send(n).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
    }
    for _ in 0..3 {
        let (jobs, done, ask, ctx) = (jobs.clone(), done.clone(), ask.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (Ok(db), mut prober) = (Db::open(), None) else { return };
            loop {
                let Ok(j) = jobs.lock().unwrap().recv() else { return };
                let Job::Path(p, born) = j else {
                    let _ = ask.send(j);
                    continue;
                };
                if prober.is_none() {
                    prober = crate::probe::Prober::new().ok();
                }
                let cfg = db.settings();
                let quick = crate::db::Settings { online: false, ..cfg.clone() };
                let got = prober.as_ref().and_then(|pr| crate::identify::ingest(&db, pr, &p, &quick, false, born));
                let n = match got {
                    Some(i) if cfg.online && curious(&i) => {
                        let _ = done.send(News::Quiet);
                        let _ = ask.send(Job::Look(Box::new(i)));
                        ctx.request_repaint();
                        continue;
                    }
                    Some(i) => News::Added(i.headline()),
                    None => {
                        if born.is_some() {
                            db.skip(&p.to_string_lossy(), std::fs::metadata(&p).map(|m| m.len() as i64).unwrap_or(0));
                        }
                        News::Failed(crate::player::name_of(&p.to_string_lossy()))
                    }
                };
                if done.send(n).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
    }
    (tx, done, news)
}

/// Once per library: put right what earlier versions wrote.
pub fn mend(db: &Db) {
    if db.kv("mended").as_deref() == Some("2") {
        return;
    }
    db.batch(|db| {
        for i in db.all() {
            let old = i.title.clone();
            let new = crate::identify::undated(&old);
            if is_sample(&i) && i.played_at == 0 && i.duration > 0.0 {
                db.remove(i.id);
                db.skip(&i.path, i.size);
            } else {
                if new != old {
                    let _ = db.put(&Item { title: new, ..i.clone() });
                }
                let born = std::fs::metadata(&i.path).ok().and_then(|m| m.created().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
                if let Some(b) = born.filter(|b| *b > 0 && *b < i.added_at) {
                    db.set_added(i.id, b);
                }
            }
        }
        db.set_kv("mended", "2");
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projects_are_left_alone() {
        let n = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(is_project(&n(&["src", "package.json"])));
        assert!(is_project(&n(&["game.uproject"])));
        assert!(!is_project(&n(&["season 1", "cover.jpg"])));
    }
    #[test]
    fn moved_films_are_recognised() {
        let i = Item { path: "C:\\Downloads\\Film.2024.mkv".into(), size: 5_000_000, ..Default::default() };
        assert_eq!(alike(&i, "film.2024.MKV", 5_000_000), 3);
        assert_eq!(alike(&i, "My film.mkv", 5_000_000), 2);
        assert_eq!(alike(&i, "Film.2024.mkv", 7), 1);
        assert_eq!(alike(&i, "Other.mkv", 7), 0);
        assert_eq!(alike(&i, "Other.mp4", 5_000_000), 0);
        assert!(is_lost("C:\\nowhere at all\\x.mkv") && !is_lost(""));
    }
    #[test]
    fn samples_are_not_songs() {
        let s = |d, a: &str| Item { kind: "song".into(), duration: d, artist: a.into(), ..Default::default() };
        assert!(is_sample(&s(4.0, "")));
        assert!(!is_sample(&s(30.0, "Drake")) && !is_sample(&s(147.0, "")));
    }
}
