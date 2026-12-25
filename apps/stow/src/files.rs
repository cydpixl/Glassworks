//! What a file is, how it is named for people, and how a folder is put in order.
use eframe::egui::Color32;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, PartialOrd, Ord)]
pub enum Kind {
    Folder,
    Photo,
    Video,
    Music,
    Doc,
    Code,
    Archive,
    App,
    Design,
    Font,
    Other,
}
pub const SHELVES: [Kind; 8] = [Kind::Photo, Kind::Video, Kind::Music, Kind::Doc, Kind::Archive, Kind::App, Kind::Design, Kind::Font];

impl Kind {
    #[rustfmt::skip]
    pub fn of(ext: &str) -> Kind {
        match ext {
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "heif" | "avif" | "tif" | "tiff" | "ico" | "jfif" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "tga" | "dds" | "exr" | "hdr" => Kind::Photo,
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "flv" | "mpg" | "mpeg" | "m2ts" | "3gp" | "ogv" | "vob" => Kind::Video,
            "mp3" | "flac" | "wav" | "m4a" | "aac" | "ogg" | "opus" | "wma" | "aiff" | "aif" | "alac" | "mid" | "midi" | "m4b" => Kind::Music,
            "pdf" | "doc" | "docx" | "txt" | "md" | "rtf" | "odt" | "xls" | "xlsx" | "csv" | "ods" | "ppt" | "pptx" | "odp" | "epub" | "mobi" | "ics" | "vcf" | "srt" | "vtt" | "log" | "pages" | "one" => Kind::Doc,
            "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "html" | "htm" | "css" | "scss" | "json" | "xml" | "yml" | "yaml" | "toml" | "c" | "h" | "cpp" | "hpp" | "cs" | "java" | "kt" | "go" | "rb" | "php" | "swift" | "lua" | "luau" | "gd"
            | "sh" | "ps1" | "psm1" | "bat" | "cmd" | "sql" | "ini" | "cfg" | "conf" | "vue" | "svelte" | "glsl" | "hlsl" | "wgsl" | "frag" | "vert" | "ahk" | "reg" | "ipynb" | "verse" | "tscn" | "tres" | "lock" => Kind::Code,
            "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst" | "tgz" | "iso" | "cab" | "img" => Kind::Archive,
            "exe" | "msi" | "msix" | "msixbundle" | "appx" | "appxbundle" | "appinstaller" | "lnk" | "url" | "apk" | "jar" | "scr" => Kind::App,
            "psd" | "ai" | "aep" | "prproj" | "fig" | "svg" | "blend" | "fbx" | "obj" | "glb" | "gltf" | "stl" | "xd" | "drp" | "rbxl" | "rbxlx" | "rbxm" | "eps" | "indd" | "kra" | "spp" | "c4d" | "ztl" | "usd" | "usdz" => Kind::Design,
            "ttf" | "otf" | "woff" | "woff2" => Kind::Font,
            _ => Kind::Other,
        }
    }
    pub fn plural(self) -> &'static str {
        match self {
            Kind::Folder => "Folders",
            Kind::Photo => "Photos",
            Kind::Video => "Videos",
            Kind::Music => "Music",
            Kind::Doc => "Documents",
            Kind::Code => "Code",
            Kind::Archive => "Archives",
            Kind::App => "Apps",
            Kind::Design => "Design and 3D",
            Kind::Font => "Fonts",
            Kind::Other => "Everything else",
        }
    }
    pub fn one(self) -> &'static str {
        match self {
            Kind::Folder => "Folder",
            Kind::Photo => "Photo",
            Kind::Video => "Video",
            Kind::Music => "Audio",
            Kind::Doc => "Document",
            Kind::Code => "Code",
            Kind::Archive => "Archive",
            Kind::App => "App",
            Kind::Design => "Design",
            Kind::Font => "Font",
            Kind::Other => "File",
        }
    }
    pub fn glyph(self) -> &'static str {
        use egui_phosphor::regular as ic;
        match self {
            Kind::Folder => ic::FOLDER,
            Kind::Photo => ic::IMAGE,
            Kind::Video => ic::FILM_STRIP,
            Kind::Music => ic::MUSIC_NOTES,
            Kind::Doc => ic::FILE_TEXT,
            Kind::Code => ic::CODE,
            Kind::Archive => ic::PACKAGE,
            Kind::App => ic::APP_WINDOW,
            Kind::Design => ic::CUBE,
            Kind::Font => ic::TEXT_AA,
            Kind::Other => ic::FILE,
        }
    }
    pub fn color(self) -> Color32 {
        let (r, g, b) = match self {
            Kind::Folder => (128, 104, 196),
            Kind::Photo => (226, 104, 138),
            Kind::Video => (120, 92, 220),
            Kind::Music => (232, 96, 78),
            Kind::Doc => (58, 124, 214),
            Kind::Code => (30, 146, 134),
            Kind::Archive => (196, 134, 46),
            Kind::App => (84, 106, 140),
            Kind::Design => (190, 82, 186),
            Kind::Font => (92, 128, 70),
            Kind::Other => (120, 118, 132),
        };
        Color32::from_rgb(r, g, b)
    }
}

/// Lives in the cloud: reading it would start a download.
pub const CLOUD: u32 = 0x1000 | 0x40000 | 0x400000;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub size: u64,
    pub modified: i64,
    pub created: i64,
    pub attrs: u32,
    pub kind: Kind,
    /// the name as shown to people
    pub nice: String,
    /// extra line: where it was, for things in the bin
    pub note: String,
}
/// Windows counts 100 ns ticks from 1601.
pub fn unix(ft: u64) -> i64 {
    (ft / 10_000_000) as i64 - 11_644_473_600
}
impl Entry {
    pub fn new(path: PathBuf, m: &std::fs::Metadata, clean: bool) -> Entry {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string_lossy().into_owned());
        let dir = m.is_dir();
        let kind = if dir { Kind::Folder } else { Kind::of(&ext(&name)) };
        let modified = unix(m.last_write_time());
        let created = unix(m.creation_time());
        let nice = if clean { nice_name(&name, kind, modified) } else { name.clone() };
        Entry { name, path, dir, size: if dir { 0 } else { m.len() }, modified, created, attrs: m.file_attributes(), kind, nice, note: String::new() }
    }
    pub fn at(path: &Path, clean: bool) -> Option<Entry> {
        std::fs::metadata(path).or_else(|_| std::fs::symlink_metadata(path)).ok().map(|m| Entry::new(path.to_path_buf(), &m, clean))
    }
    pub fn ext(&self) -> String {
        if self.dir { String::new() } else { ext(&self.name) }
    }
    /// When it turned up here, whichever is later.
    pub fn arrived(&self) -> i64 {
        self.modified.max(self.created)
    }
    pub fn hidden(&self) -> bool {
        self.attrs & 6 != 0
    }
    pub fn cloud(&self) -> bool {
        self.attrs & CLOUD != 0
    }
    pub fn picture(&self) -> bool {
        matches!(self.kind, Kind::Photo | Kind::Video)
    }
}
pub fn ext(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 && name.len() - i <= 13 => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}
pub fn stem(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 && name.len() - i <= 13 => &name[..i],
        _ => name,
    }
}

// ------------------------------------------------------------ names

/// Names a person would give: release tags, underscores and machine-made ids are tidied away.
/// Only for showing (and for Tidy, when asked): the file itself keeps its name.
pub fn nice_name(name: &str, kind: Kind, when: i64) -> String {
    if matches!(kind, Kind::Folder | Kind::Code | Kind::App | Kind::Other | Kind::Font) || name.starts_with('.') {
        return name.to_string();
    }
    let mut s = stem(name).replace("%20", " ");
    let bare: String = s.chars().filter(|c| c.is_alphanumeric()).collect();
    let digits = bare.chars().filter(|c| c.is_ascii_digit()).count();
    // {19A94808-1B51-...} or a long hash: nobody named this
    if bare.len() >= 24 && bare.chars().all(|c| c.is_ascii_hexdigit()) && digits > 4 {
        return format!("{} from {}", kind.one(), date_time(when));
    }
    let low = s.to_lowercase();
    if matches!(kind, Kind::Photo | Kind::Video) && ["screenshot", "screen shot", "screenrecording", "screen recording"].iter().any(|p| low.starts_with(p)) && digits >= 8 {
        return format!("{} from {}", if low.contains("record") { "Screen recording" } else { "Screenshot" }, date_time(when));
    }
    if matches!(kind, Kind::Photo | Kind::Video) && let Some(t) = camera(&s) {
        return t;
    }
    if kind == Kind::Video && let Some(t) = release(&s) {
        return t;
    }
    if !s.contains(' ') {
        s = s.replace('_', " ");
    }
    // a site's long number on the end of a clip
    let mut out: Vec<String> = vec![];
    for w in s.split_whitespace() {
        if w.len() >= 15 && w.chars().all(|c| c.is_ascii_digit()) && !out.is_empty() {
            out.push(format!("\u{b7} {}", &w[w.len() - 4..]));
        } else {
            out.push(w.into());
        }
    }
    let s = out.join(" ");
    if s.trim().is_empty() { name.to_string() } else { s }
}
/// "IMG_20250103_112143", "PXL_20250103_112143456", "20250103_112143": the moment it was taken.
fn camera(s: &str) -> Option<String> {
    let t = s.trim_start_matches(|c: char| c.is_ascii_alphabetic()).trim_start_matches(['_', '-', ' ']);
    if s.len() - t.len() > 6 {
        return None;
    }
    let t = t.as_bytes();
    if t.len() < 15 || !t[..8].iter().all(u8::is_ascii_digit) || !matches!(t[8], b'_' | b'-' | b' ') || !t[9..15].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n = |a: usize, b: usize| t[a..b].iter().fold(0u32, |v, d| v * 10 + (d - b'0') as u32);
    let l = Local { y: n(0, 4) as i32, m: n(4, 6), d: n(6, 8), hh: n(9, 11), mm: n(11, 13), dow: 0 };
    if !(1990..2100).contains(&l.y) || !(1..=12).contains(&l.m) || !(1..=31).contains(&l.d) || l.hh > 23 || l.mm > 59 {
        return None;
    }
    // what follows tells apart bursts and copies: "(2)", "~2"
    let rest = std::str::from_utf8(&t[15..]).ok()?.trim_start_matches(|c: char| c.is_ascii_digit()).trim_matches(['_', '-', ' ', '.']);
    let s = format!("{} {} {}, {}", l.d, &month(l)[..3], l.y, clock(l));
    Some(if rest.is_empty() { s } else { format!("{s} {rest}") })
}
/// "Harry.Potter.2001.1080p.WEB-DL" to "Harry Potter (2001)", "Show.S02E05.x264" to "Show S02E05".
fn release(s: &str) -> Option<String> {
    let w: Vec<&str> = s.split(['.', '_', ' ']).filter(|w| !w.is_empty()).collect();
    if w.len() < 3 {
        return None;
    }
    let junk = |x: &str| {
        let x = x.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        ["1080p", "720p", "2160p", "480p", "4k", "x264", "x265", "h264", "h265", "hevc", "bluray", "brrip", "webrip", "web-dl", "web", "hdtv", "dvdrip", "amzn", "hdr", "remux", "uhd"].contains(&x.as_str())
    };
    let j = w.iter().position(|x| junk(x))?;
    let episode = |x: &str| {
        let x = x.to_ascii_lowercase();
        x.len() >= 4 && x.starts_with('s') && x.contains('e') && x[1..].chars().all(|c| c.is_ascii_digit() || c == 'e')
    };
    let title = |k: usize| w[..k].join(" ");
    if let Some(k) = w[..j].iter().position(|x| episode(x)).filter(|k| *k > 0) {
        return Some(format!("{} {}", title(k), w[k].to_uppercase()));
    }
    let year = |x: &str| x.trim_matches(['(', ')', '[', ']']).parse::<u32>().ok().filter(|y| (1900..2100).contains(y));
    if let Some(k) = w[..j].iter().rposition(|x| year(x).is_some()).filter(|k| *k > 0) {
        return Some(format!("{} ({})", title(k), year(w[k]).unwrap()));
    }
    (j > 0).then(|| title(j))
}
/// Makes a shown name safe to use as a real one.
pub fn file_name(nice: &str) -> String {
    let s: String = nice.chars().map(|c| if c == ':' { '.' } else if "\\/*?\"<>|".contains(c) || c.is_control() { '-' } else { c }).collect();
    s.replace('\u{b7}', "-").trim().trim_end_matches('.').to_string()
}
/// `name (2).ext`, `name (3).ext`... until nothing is in the way.
pub fn free_path(p: &Path) -> PathBuf {
    if std::fs::symlink_metadata(p).is_err() {
        return p.to_path_buf();
    }
    let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let s = if p.is_dir() { n.as_str() } else { stem(&n) };
    let e = &n[s.len()..];
    (2..).map(|i| p.with_file_name(format!("{s} ({i}){e}"))).find(|q| std::fs::symlink_metadata(q).is_err()).unwrap()
}

// ------------------------------------------------------------ numbers and dates

pub fn size(b: u64) -> String {
    let u = ["bytes", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1000.0 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} bytes")
    } else if v >= 100.0 {
        format!("{v:.0} {}", u[i])
    } else {
        format!("{v:.1} {}", u[i])
    }
}
pub fn count(n: usize, one: &str) -> String {
    let mut s = n.to_string();
    let mut i = s.len() as i32 - 3;
    while i > 0 {
        s.insert(i as usize, ',');
        i -= 3;
    }
    if n == 1 { format!("1 {one}") } else { format!("{s} {one}s") }
}
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Local {
    pub y: i32,
    pub m: u32,
    pub d: u32,
    pub hh: u32,
    pub mm: u32,
    pub dow: u32,
}
impl Local {
    /// days since a fixed point, to compare calendar days
    pub fn day(self) -> i64 {
        let (y, m) = if self.m <= 2 { (self.y as i64 - 1, self.m as i64 + 9) } else { (self.y as i64, self.m as i64 - 3) };
        365 * y + y / 4 - y / 100 + y / 400 + (m * 306 + 5) / 10 + self.d as i64
    }
}
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}
pub fn local(t: i64) -> Local {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::*;
    let v = ((t + 11_644_473_600).max(0) as u64) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 };
    let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        let _ = FileTimeToSystemTime(&ft, &mut u);
        let _ = SystemTimeToTzSpecificLocalTime(None, &u, &mut l);
    }
    Local { y: l.wYear as i32, m: (l.wMonth as u32).clamp(1, 12), d: l.wDay as u32, hh: l.wHour as u32, mm: l.wMinute as u32, dow: l.wDayOfWeek as u32 % 7 }
}
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
fn month(l: Local) -> &'static str {
    MONTHS[l.m as usize - 1]
}
fn clock(l: Local) -> String {
    format!("{}:{:02} {}", if l.hh.is_multiple_of(12) { 12 } else { l.hh % 12 }, l.mm, if l.hh < 12 { "AM" } else { "PM" })
}
pub fn date_time(t: i64) -> String {
    let l = local(t);
    format!("{} {} {}, {}", l.d, &month(l)[..3], l.y, clock(l))
}
/// "2:14 PM", "Yesterday", "Tuesday", "3 May", "3 May 2023"
pub fn when(t: i64) -> String {
    let (l, n) = (local(t), local(now()));
    let mon = &month(l)[..3];
    match n.day() - l.day() {
        0 => clock(l),
        1 => "Yesterday".into(),
        2..=6 => DAYS[l.dow as usize].into(),
        _ if l.y == n.y => format!("{} {mon}", l.d),
        _ => format!("{} {mon} {}", l.d, l.y),
    }
}
/// Heading for a stretch of time; the number keeps headings in order.
pub fn era(t: i64, n: Local) -> (i64, String) {
    let l = local(t);
    match n.day() - l.day() {
        i64::MIN..=0 => (0, "Today".into()),
        1 => (1, "Yesterday".into()),
        2..=6 => (2, "Earlier this week".into()),
        7..=13 => (3, "Last week".into()),
        _ if l.y == n.y && l.m == n.m => (4, "Earlier this month".into()),
        _ if l.y == n.y => (20 - l.m as i64, month(l).into()),
        _ => (100 + (n.y - l.y) as i64 * 12 - l.m as i64, format!("{} {}", month(l), l.y)),
    }
}

// ------------------------------------------------------------ order

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize, Default)]
pub enum Sort {
    #[default]
    Name,
    Date,
    Size,
    Kind,
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize, Default)]
pub enum Group {
    #[default]
    Auto,
    None,
    Date,
    Kind,
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize, Default)]
pub enum Layout {
    #[default]
    Auto,
    Grid,
    List,
    Gallery,
}
/// How one folder is shown. Auto means Stow decides from what is inside.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct View {
    pub layout: Layout,
    pub sort: Option<Sort>,
    pub up: Option<bool>,
    pub group: Group,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shown {
    pub layout: Layout,
    pub sort: Sort,
    /// ascending
    pub up: bool,
    pub group: Group,
}
impl View {
    pub fn settle(self, items: &[Entry], timeline: bool) -> Shown {
        let files = items.iter().filter(|e| !e.dir).count();
        let pics = items.iter().filter(|e| e.picture()).count();
        let wordy = items.iter().filter(|e| matches!(e.kind, Kind::Code | Kind::Music | Kind::Doc | Kind::Other)).count();
        let mut kinds: HashMap<Kind, usize> = HashMap::new();
        items.iter().filter(|e| !e.dir).for_each(|e| *kinds.entry(e.kind).or_default() += 1);
        let layout = match self.layout {
            Layout::Auto if pics >= 6 && pics * 10 >= items.len() * 7 => Layout::Gallery,
            Layout::Auto if files > 8 && wordy * 10 > items.len() * 7 => Layout::List,
            Layout::Auto => Layout::Grid,
            l => l,
        };
        let sort = self.sort.unwrap_or(if timeline || layout == Layout::Gallery { Sort::Date } else { Sort::Name });
        let group = match self.group {
            Group::Auto if sort == Sort::Date => Group::Date,
            Group::Auto if sort == Sort::Kind || self.sort.is_none() && files >= 14 && kinds.len() >= 3 => Group::Kind,
            Group::Auto => Group::None,
            g => g,
        };
        Shown { layout, sort, up: self.up.unwrap_or(matches!(sort, Sort::Name | Sort::Kind)), group }
    }
}
/// Names in the order people expect: 2 before 10, case ignored.
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    fn num(i: &mut std::iter::Peekable<std::str::Chars>) -> u128 {
        let mut v = 0u128;
        while let Some(d) = i.peek().and_then(|c| c.to_digit(10)) {
            v = v.saturating_mul(10).saturating_add(d as u128);
            i.next();
        }
        v
    }
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        let o = match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Equal,
            (None, _) => return Less,
            (_, None) => return Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => num(&mut a).cmp(&num(&mut b)),
            (Some(x), Some(y)) => {
                a.next();
                b.next();
                x.to_lowercase().cmp(y.to_lowercase())
            }
        };
        if o.is_ne() {
            return o;
        }
    }
}
/// Order of the items plus headings: (title, how many). An empty title means no heading.
pub fn arrange(items: &[Entry], pass: impl Fn(&Entry) -> bool, v: Shown) -> (Vec<usize>, Vec<(String, usize)>) {
    let n = local(now());
    let mut keyed: Vec<(i64, String, usize)> = items
        .iter()
        .enumerate()
        .filter(|(_, e)| pass(e))
        .map(|(i, e)| {
            let (k, t) = match v.group {
                // folders keep to themselves, except on a timeline
                _ if e.dir && v.sort != Sort::Date => (i64::MIN, if v.group == Group::None { String::new() } else { "Folders".into() }),
                Group::Date => {
                    let (k, t) = era(e.arrived(), n);
                    (if v.up { -k } else { k }, t)
                }
                Group::Kind => (e.kind as i64, e.kind.plural().to_string()),
                _ => (0, String::new()),
            };
            (k, t, i)
        })
        .collect();
    keyed.sort_by(|a, b| {
        a.0.cmp(&b.0).then_with(|| {
            let (x, y) = (&items[a.2], &items[b.2]);
            let o = match v.sort {
                // photos named after a moment read as dates but must still line up in time
                Sort::Name if x.kind == Kind::Photo && y.kind == Kind::Photo => natural(&x.name, &y.name),
                Sort::Name => natural(&x.nice, &y.nice),
                Sort::Date => x.arrived().cmp(&y.arrived()),
                Sort::Size => x.size.cmp(&y.size),
                Sort::Kind => x.kind.cmp(&y.kind).then_with(|| x.ext().cmp(&y.ext())),
            };
            (if v.up { o } else { o.reverse() }).then_with(|| natural(&x.name, &y.name))
        })
    });
    let mut heads: Vec<(i64, String, usize)> = vec![];
    for (k, t, _) in &keyed {
        match heads.last_mut() {
            Some(h) if h.0 == *k => h.2 += 1,
            _ => heads.push((*k, t.clone(), 1)),
        }
    }
    (keyed.into_iter().map(|k| k.2).collect(), heads.into_iter().map(|h| (h.1, h.2)).collect())
}

// ------------------------------------------------------------ places

pub fn known(id: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::*;
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}
#[derive(Clone)]
pub struct Spot {
    pub name: &'static str,
    pub glyph: &'static str,
    pub path: PathBuf,
}
pub fn spots() -> Vec<Spot> {
    use egui_phosphor::regular as ic;
    use windows::Win32::UI::Shell::*;
    [
        ("Desktop", ic::DESKTOP, FOLDERID_Desktop),
        ("Downloads", ic::DOWNLOAD_SIMPLE, FOLDERID_Downloads),
        ("Documents", ic::FILE_TEXT, FOLDERID_Documents),
        ("Pictures", ic::IMAGES, FOLDERID_Pictures),
        ("Videos", ic::FILM_STRIP, FOLDERID_Videos),
        ("Music", ic::MUSIC_NOTES, FOLDERID_Music),
    ]
    .into_iter()
    .filter_map(|(name, glyph, id)| known(&id).filter(|p| p.is_dir()).map(|path| Spot { name, glyph, path }))
    .collect()
}
#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub path: PathBuf,
    pub name: String,
    pub total: u64,
    pub free: u64,
}
pub fn drives() -> Vec<Drive> {
    use windows::Win32::Storage::FileSystem::*;
    use windows::core::HSTRING;
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let letter = (b'A' + i) as char;
            let root = format!("{letter}:\\");
            let h = HSTRING::from(&root);
            let (mut total, mut free) = (0, 0);
            let mut label = [0u16; 64];
            unsafe {
                GetDiskFreeSpaceExW(&h, Some(&mut free), Some(&mut total), None).ok()?;
                let _ = GetVolumeInformationW(&h, Some(&mut label), None, None, None, None);
            }
            let l = String::from_utf16_lossy(&label).trim_end_matches('\0').to_string();
            let name = if l.is_empty() { format!("Drive {letter}") } else { format!("{l} ({letter})") };
            Some(Drive { path: root.into(), name, total, free })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert_eq!(nice_name("IMG_20250103_142143.jpg", Kind::Photo, 0), "3 Jan 2025, 2:21 PM");
        assert_eq!(nice_name("IMG_20250103_146143.jpg", Kind::Photo, 0), "IMG 20250103 146143");
        let v = |s| nice_name(s, Kind::Video, 0);
        assert_eq!(v("Harry.Potter.and.the.Philosophers.Stone.2001.1080p.AMZN.WEB-DL.DDP5.1.mkv"), "Harry Potter and the Philosophers Stone (2001)");
        assert_eq!(v("The.Show.S02E05.720p.x264.mkv"), "The Show S02E05");
        assert_eq!(v("Blade.Runner.2049.2017.2160p.mkv"), "Blade Runner 2049 (2017)");
        assert_eq!(v("Minecraft_1465157529695682560.mp4"), "Minecraft \u{b7} 2560");
        assert_eq!(v("My holiday.mp4"), "My holiday");
        assert!(nice_name("{19A94808-1B51-46FB-80EF-AE2EA83106FA}.png", Kind::Photo, 0).starts_with("Photo from"));
        assert_eq!(nice_name("main_file.rs", Kind::Code, 0), "main_file.rs");
        assert_eq!(nice_name("Tax return 2024.pdf", Kind::Doc, 0), "Tax return 2024");
        assert_eq!(nice_name("caf\u{e9}_\u{1f600}.pdf", Kind::Doc, 0), "caf\u{e9} \u{1f600}");
    }
    #[test]
    fn order() {
        let mut l = vec!["b10", "b2", "A1", "b02x"];
        l.sort_by(|a, b| natural(a, b));
        assert_eq!(l, ["A1", "b2", "b02x", "b10"]);
        assert_eq!(size(0), "0 bytes");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(count(1234567, "file"), "1,234,567 files");
        assert_eq!(ext("a.tar.gz"), "gz");
        assert_eq!(ext(".gitignore"), "");
        assert_eq!(file_name("a? b."), "a- b");
    }
    #[test]
    fn days() {
        let d = |y, m, d| Local { y, m, d, ..Default::default() }.day();
        assert_eq!(d(2026, 3, 1) - d(2026, 2, 28), 1);
        assert_eq!(d(2024, 3, 1) - d(2024, 2, 28), 2);
        assert_eq!(d(2027, 1, 1) - d(2026, 12, 31), 1);
    }
}
