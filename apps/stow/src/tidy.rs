//! Putting a messy folder in order, and renaming many files at once. Both show what will happen first.
use crate::files::{Entry, Kind, file_name, nice_name, now, stem};
use crate::ops::Job;
use std::path::{Path, PathBuf};

pub struct Heap {
    pub on: bool,
    pub folder: &'static str,
    pub kind: Kind,
    pub items: Vec<Entry>,
}
pub struct Tidy {
    pub dir: PathBuf,
    pub heaps: Vec<Heap>,
    /// give files their tidied names as well
    pub names: bool,
}
fn folder_for(k: Kind) -> Option<&'static str> {
    Some(match k {
        Kind::Photo => "Pictures",
        Kind::Video => "Videos",
        Kind::Music => "Music",
        Kind::Doc => "Documents",
        Kind::Code => "Code",
        Kind::Archive => "Archives",
        Kind::App => "Installers and apps",
        Kind::Design => "Design and 3D",
        Kind::Font => "Fonts",
        Kind::Folder | Kind::Other => return None,
    })
}
/// Something is still writing to it.
fn unfinished(e: &Entry) -> bool {
    matches!(e.ext().as_str(), "crdownload" | "part" | "partial" | "tmp" | "download" | "opdownload") || e.size == 0
}
impl Tidy {
    /// Loose files in `dir`, sorted into folders beside them. Folders, shortcuts and hidden files stay where they are.
    pub fn plan(dir: &Path, names: bool, since: i64) -> Tidy {
        let mut all: Vec<Entry> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|f| f.metadata().ok().map(|m| Entry::new(f.path(), &m, true))).filter(|e| !e.dir && !e.hidden() && e.arrived() >= since).collect();
        // a download next to its half-finished self is not finished
        let busy: Vec<String> = all.iter().filter(|e| unfinished(e)).map(|e| stem(&e.name).to_lowercase()).collect();
        all.retain(|e| folder_for(e.kind).is_some() && !unfinished(e) && !matches!(e.ext().as_str(), "lnk" | "url") && !busy.contains(&e.name.to_lowercase()));
        let mut heaps: Vec<Heap> = vec![];
        for e in all {
            match heaps.iter_mut().find(|h| h.kind == e.kind) {
                Some(h) => h.items.push(e),
                None => heaps.push(Heap { on: true, folder: folder_for(e.kind).unwrap(), kind: e.kind, items: vec![e] }),
            }
        }
        heaps.sort_by_key(|h| std::cmp::Reverse(h.items.len()));
        Tidy { dir: dir.to_path_buf(), heaps, names }
    }
    /// Only what has been left alone for a while.
    pub fn settled(&mut self, secs: i64) {
        let t = now() - secs;
        self.heaps.iter_mut().for_each(|h| h.items.retain(|e| e.arrived() < t));
        self.heaps.retain(|h| !h.items.is_empty());
    }
    pub fn count(&self) -> usize {
        self.heaps.iter().filter(|h| h.on).map(|h| h.items.len()).sum()
    }
    pub fn job(&self) -> Option<Job> {
        let pairs: Vec<(PathBuf, PathBuf)> = self
            .heaps
            .iter()
            .filter(|h| h.on)
            .flat_map(|h| {
                h.items.iter().map(|e| {
                    let n = if self.names { renamed(e) } else { e.name.clone() };
                    (e.path.clone(), self.dir.join(h.folder).join(n))
                })
            })
            .collect();
        let said = format!("{} put away", crate::files::count(pairs.len(), "file"));
        (!pairs.is_empty()).then_some(Job::Place { pairs, said, sweep: vec![] })
    }
}
/// The tidied name as a real file name, ending kept.
pub fn renamed(e: &Entry) -> String {
    if e.dir {
        return e.name.clone();
    }
    let s = file_name(&nice_name(&e.name, e.kind, e.modified));
    // kinds that keep their name already carry the ending
    if s.is_empty() || matches!(e.kind, Kind::Code | Kind::App | Kind::Other | Kind::Font) { e.name.clone() } else { format!("{s}{}", &e.name[stem(&e.name).len()..]) }
}

#[derive(Clone, Copy, PartialEq)]
pub enum How {
    Number,
    Replace,
    Clean,
}
pub struct Batch {
    pub items: Vec<Entry>,
    pub how: How,
    pub base: String,
    pub find: String,
    pub with: String,
}
impl Batch {
    pub fn new(items: Vec<Entry>) -> Batch {
        let first = items.first().map(|e| stem(&e.name).trim_end_matches(|c: char| c.is_ascii_digit() || " _-()".contains(c)).to_string()).unwrap_or_default();
        Batch { items, how: How::Number, base: if first.is_empty() { "File".into() } else { first }, find: String::new(), with: String::new() }
    }
    pub fn name(&self, i: usize) -> String {
        let e = &self.items[i];
        let s = if e.dir { e.name.as_str() } else { stem(&e.name) };
        let tail = &e.name[s.len()..];
        let n = match self.how {
            How::Number => {
                let w = self.items.len().to_string().len().max(2);
                format!("{} {:0w$}{tail}", file_name(&self.base), i + 1)
            }
            How::Replace if self.find.is_empty() => e.name.clone(),
            How::Replace => format!("{}{tail}", file_name(&s.replace(&self.find, &self.with))),
            How::Clean => renamed(e),
        };
        if stem(&n).trim().is_empty() { e.name.clone() } else { n.trim().to_string() }
    }
    pub fn job(&self) -> Option<Job> {
        let pairs: Vec<(PathBuf, PathBuf)> = (0..self.items.len()).map(|i| (self.items[i].path.clone(), self.items[i].path.with_file_name(self.name(i)))).filter(|(a, b)| a != b).collect();
        let said = format!("{} renamed", crate::files::count(pairs.len(), "item"));
        (!pairs.is_empty()).then_some(Job::Place { pairs, said, sweep: vec![] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plans() {
        let d = std::env::temp_dir().join(format!("stow-tidy-{}", std::process::id()));
        std::fs::create_dir_all(d.join("keep")).unwrap();
        for n in ["a.png", "b_c.png", "s.mp3", "x.zip", "x.zip.crdownload", "y.lnk", "what"] {
            std::fs::write(d.join(n), "1").unwrap();
        }
        let t = Tidy::plan(&d, true, 0);
        assert_eq!(t.count(), 3, "half-finished, shortcuts and unknown files stay");
        let Some(Job::Place { pairs, .. }) = t.job() else { panic!() };
        assert!(pairs.contains(&(d.join("b_c.png"), d.join("Pictures").join("b c.png"))));
        let mut t = Tidy::plan(&d, true, 0);
        t.settled(300);
        assert!(t.job().is_none(), "new files are left alone at first");
        let e: Vec<Entry> = ["a.png", "b_c.png"].iter().map(|n| Entry::at(&d.join(n), true).unwrap()).collect();
        let mut b = Batch::new(e);
        b.base = "Trip".into();
        assert_eq!(b.name(1), "Trip 02.png");
        (b.how, b.find, b.with) = (How::Replace, "b_".into(), "z".into());
        assert_eq!((b.name(0), b.name(1)), ("a.png".into(), "zc.png".into()));
        std::fs::remove_dir_all(d).unwrap();
    }
}
