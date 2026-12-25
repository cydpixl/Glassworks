//! The library on disk (SQLite) and the settings.
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub fn data_dir() -> PathBuf {
    let d = std::env::var_os("REEL_DATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Reel"));
    let _ = std::fs::create_dir_all(d.join("art"));
    d
}
/// This program used to be called Echelon. Its library is copied once; the old one is left exactly as it is.
pub fn adopt() {
    if std::env::var_os("REEL_DATA").is_some() {
        return;
    }
    let (to, from) = (data_dir(), PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Echelon"));
    if !to.join("library.db").exists() && from.join("library.db").exists() {
        let _ = copy_library(&from, &to);
    }
}
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let t = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &t)?;
        } else if !t.exists() {
            std::fs::copy(e.path(), t)?;
        }
    }
    Ok(())
}
pub fn copy_library(from: &Path, to: &Path) -> Result<(), String> {
    let e = |e: rusqlite::Error| e.to_string();
    for d in ["art", "captions", "listen"] {
        if from.join(d).is_dir() {
            copy_tree(&from.join(d), &to.join(d)).map_err(|e| e.to_string())?;
        }
    }
    // the name changes last, so a copy that was cut short is simply made again
    let tmp = to.join("library.new");
    let _ = std::fs::remove_file(&tmp);
    let old = Connection::open_with_flags(from.join("library.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(e)?;
    let _ = old.busy_timeout(std::time::Duration::from_secs(4));
    old.execute("VACUUM INTO ?1", [tmp.to_string_lossy()]).map_err(e)?;
    drop(old);
    let c = Connection::open(&tmp).map_err(e)?;
    let (a, b) = (from.to_string_lossy(), to.to_string_lossy());
    for col in ["poster", "backdrop", "thumb"] {
        c.execute(&format!("UPDATE items SET {col}=?2||substr({col},length(?1)+1) WHERE substr({col},1,length(?1))=?1 COLLATE NOCASE"), [&a, &b]).map_err(e)?;
    }
    drop(c);
    std::fs::rename(&tmp, to.join("library.db")).map_err(|e| e.to_string())
}
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: i64,
    pub path: String,
    /// movie, episode, song, clip, video
    pub kind: String,
    pub title: String,
    pub year: i64,
    pub show: String,
    pub season: i64,
    pub episode: i64,
    pub artist: String,
    pub album: String,
    /// X, TikTok, Instagram, YouTube, ...
    pub platform: String,
    pub handle: String,
    /// when it was posted or recorded (unix seconds)
    pub made_at: i64,
    pub duration: f64,
    pub width: i64,
    pub height: i64,
    pub codec: String,
    pub poster: String,
    pub backdrop: String,
    pub thumb: String,
    pub overview: String,
    pub genres: String,
    pub added_at: i64,
    pub played_at: i64,
    pub position: f64,
    pub finished: bool,
    pub size: i64,
    pub source_url: String,
    /// where the file was before Reel tidied it away; empty if it was not moved
    pub moved_from: String,
}
const COLS: &str = "id,path,kind,title,year,show,season,episode,artist,album,platform,handle,made_at,duration,width,height,codec,poster,backdrop,thumb,overview,genres,added_at,played_at,position,finished,size,source_url,moved_from";

impl Item {
    fn from_row(r: &Row) -> rusqlite::Result<Item> {
        Ok(Item {
            id: r.get(0)?,
            path: r.get(1)?,
            kind: r.get(2)?,
            title: r.get(3)?,
            year: r.get(4)?,
            show: r.get(5)?,
            season: r.get(6)?,
            episode: r.get(7)?,
            artist: r.get(8)?,
            album: r.get(9)?,
            platform: r.get(10)?,
            handle: r.get(11)?,
            made_at: r.get(12)?,
            duration: r.get(13)?,
            width: r.get(14)?,
            height: r.get(15)?,
            codec: r.get(16)?,
            poster: r.get(17)?,
            backdrop: r.get(18)?,
            thumb: r.get(19)?,
            overview: r.get(20)?,
            genres: r.get(21)?,
            added_at: r.get(22)?,
            played_at: r.get(23)?,
            position: r.get(24)?,
            finished: r.get(25)?,
            size: r.get(26)?,
            source_url: r.get(27)?,
            moved_from: r.get(28)?,
        })
    }
    pub fn art(&self) -> &str {
        if self.poster.is_empty() { &self.thumb } else { &self.poster }
    }
    pub fn wide_art(&self) -> &str {
        if !self.backdrop.is_empty() {
            &self.backdrop
        } else if !self.thumb.is_empty() {
            &self.thumb
        } else {
            &self.poster
        }
    }
    /// "Take Care" and "Take Care (Deluxe Version)" by the same artist sit together.
    pub fn album_key(&self) -> String {
        let a = self.album.split(['(', '[']).next().unwrap_or_default().trim().trim_end_matches(" - Single").trim_end_matches(" - EP");
        let a = if a.is_empty() { &self.album } else { a };
        format!("{}|{}", self.artist.split([',', '&']).next().unwrap_or_default().trim(), a).to_lowercase()
    }
    /// A picture of this very episode or clip, rather than of its show.
    pub fn still(&self) -> &str {
        if self.kind == "episode" && !self.thumb.is_empty() { &self.thumb } else { self.wide_art() }
    }
    /// "Movies", "Shows"...
    pub fn shelf(&self) -> &'static str {
        match self.kind.as_str() {
            "movie" => "Movies",
            "episode" => "Shows",
            "song" => "Music",
            _ => "Clips",
        }
    }
    pub fn headline(&self) -> String {
        match self.kind.as_str() {
            "movie" if self.year > 0 => format!("{} ({})", self.title, self.year),
            "episode" => {
                let t = format!("{} S{:02}E{:02}", self.show, self.season, self.episode);
                if self.title.is_empty() { t } else { format!("{t}, {}", self.title) }
            }
            "song" if !self.artist.is_empty() => format!("{}, {}", self.title, self.artist),
            _ => self.title.clone(),
        }
    }
    pub fn subline(&self) -> String {
        let mut p: Vec<String> = vec![];
        match self.kind.as_str() {
            "movie" => {
                if self.year > 0 {
                    p.push(self.year.to_string())
                }
                p.push(crate::ui::long_time(self.duration));
            }
            "episode" => p.push(format!("S{:02}E{:02} {}", self.season, self.episode, self.title)),
            "song" => p.push(self.artist.clone()),
            _ => {
                // "X clip by @someone" has already said both
                let told = !self.platform.is_empty() && self.title.starts_with(&format!("{} clip", self.platform));
                if !self.platform.is_empty() && !told {
                    p.push(self.platform.clone())
                }
                if !self.handle.is_empty() && !told {
                    p.push(format!("@{}", self.handle))
                }
                if self.made_at > 0 {
                    p.push(date(self.made_at))
                }
                if p.is_empty() {
                    p.push(crate::ui::clock(self.duration))
                }
            }
        }
        p.retain(|s| !s.trim().is_empty());
        p.join("  ")
    }
    pub fn progress(&self) -> f32 {
        if self.duration > 0.0 { (self.position / self.duration).clamp(0.0, 1.0) as f32 } else { 0.0 }
    }
}

/// "14 Aug 2026"
pub fn date(unix: i64) -> String {
    let (y, m, d) = civil(unix.div_euclid(86400));
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{d} {} {y}", M[(m - 1) as usize])
}
fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}
pub fn unix(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    (era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468) * 86400
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    // detection
    pub detect: bool,
    pub popup: bool,
    pub popup_secs: f32,
    pub online: bool,
    pub tidy_files: bool,
    pub tidy_root: String,
    pub want_movies: bool,
    pub want_shows: bool,
    pub want_music: bool,
    pub want_clips: bool,
    pub watch: Vec<String>,
    pub folders: Vec<String>,
    // playback
    pub volume: f64,
    pub resume: bool,
    pub autoplay: bool,
    pub hwdec: bool,
    pub skip: f64,
    pub sub_size: f64,
    pub sub_lang: String,
    pub audio_lang: String,
    /// 0 only when asked, 1 when the speech is in another language, 2 always
    pub cc_auto: u8,
    pub cc_online: bool,
    pub cc_listen: bool,
    pub lyrics: bool,
    /// the library keeps what is playing going
    pub keep_playing: bool,
    pub mini_w: f32,
    pub normalize: bool,
    pub eq_on: bool,
    pub eq: [f32; 10],
    pub shuffle: bool,
    pub repeat: u8,
    // look
    pub theme: String,
    pub back: crate::look::Back,
    /// a look has been chosen on the first start
    pub dressed: bool,
    pub lyric_size: f32,
    /// the sections of the music page, in the order they were last used
    pub music_view: String,
    pub cards: f32,
    pub motion: bool,
    pub ambient: bool,
    pub clarity: f32,
    /// how liquid all the glass is; 1 is the most
    pub glass: f32,
    // system
    pub autostart: bool,
    pub welcomed: bool,
}
impl Default for Settings {
    fn default() -> Self {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        Settings {
            detect: true,
            popup: true,
            popup_secs: 9.0,
            online: true,
            tidy_files: false,
            tidy_root: format!("{home}\\Videos\\Reel"),
            want_movies: true,
            want_shows: true,
            want_music: true,
            want_clips: true,
            watch: vec![format!("{home}\\Downloads")],
            folders: vec![],
            volume: 80.0,
            resume: true,
            autoplay: true,
            hwdec: true,
            skip: 10.0,
            sub_size: 42.0,
            sub_lang: "en".into(),
            audio_lang: String::new(),
            cc_auto: 1,
            cc_online: true,
            cc_listen: true,
            lyrics: true,
            keep_playing: true,
            mini_w: 620.0,
            normalize: false,
            eq_on: false,
            eq: [0.0; 10],
            shuffle: false,
            repeat: 0,
            theme: "Black".into(),
            back: Default::default(),
            dressed: false,
            lyric_size: 34.0,
            music_view: String::new(),
            cards: 1.0,
            motion: true,
            ambient: true,
            clarity: 0.6,
            glass: 1.0,
            autostart: true,
            welcomed: false,
        }
    }
}

const SCHEMA: &str = "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS items(id INTEGER PRIMARY KEY, path TEXT UNIQUE COLLATE NOCASE, kind TEXT, title TEXT, year INTEGER, show TEXT, season INTEGER, episode INTEGER,
               artist TEXT, album TEXT, platform TEXT, handle TEXT, made_at INTEGER, duration REAL, width INTEGER, height INTEGER, codec TEXT, poster TEXT, backdrop TEXT, thumb TEXT,
               overview TEXT, genres TEXT, added_at INTEGER, played_at INTEGER, position REAL, finished INTEGER, size INTEGER, source_url TEXT, moved_from TEXT);
             CREATE TABLE IF NOT EXISTS ignored(path TEXT PRIMARY KEY COLLATE NOCASE);
             CREATE TABLE IF NOT EXISTS skipped(path TEXT PRIMARY KEY COLLATE NOCASE, size INTEGER);
             CREATE TABLE IF NOT EXISTS kv(k TEXT PRIMARY KEY, v TEXT);";
pub struct Db(Connection);
type R<T> = rusqlite::Result<T>;

impl Db {
    pub fn open() -> R<Db> {
        let c = Connection::open(data_dir().join("library.db"))?;
        c.busy_timeout(std::time::Duration::from_secs(4))?;
        c.execute_batch(
            SCHEMA,
        )?;
        Ok(Db(c))
    }
    /// Changes whenever another process writes to the library.
    pub fn version(&self) -> i64 {
        self.0.query_row("PRAGMA data_version", [], |r| r.get(0)).unwrap_or(0)
    }
    pub fn all(&self) -> Vec<Item> {
        let go = || -> R<Vec<Item>> { self.0.prepare(&format!("SELECT {COLS} FROM items ORDER BY added_at DESC, id DESC"))?.query_map([], Item::from_row)?.collect() };
        go().unwrap_or_default()
    }
    pub fn get(&self, id: i64) -> Option<Item> {
        self.0.query_row(&format!("SELECT {COLS} FROM items WHERE id=?1"), [id], Item::from_row).optional().ok()?
    }
    pub fn by_path(&self, p: &str) -> Option<Item> {
        self.0.query_row(&format!("SELECT {COLS} FROM items WHERE path=?1"), [p], Item::from_row).optional().ok()?
    }
    /// Insert, or replace everything but the watch history. Returns the id.
    pub fn put(&self, i: &Item) -> R<i64> {
        self.0.execute(
            &format!(
                "INSERT INTO items({}) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28)
                 ON CONFLICT(path) DO UPDATE SET kind=excluded.kind,title=excluded.title,year=excluded.year,show=excluded.show,season=excluded.season,episode=excluded.episode,
                 artist=excluded.artist,album=excluded.album,platform=excluded.platform,handle=excluded.handle,made_at=excluded.made_at,duration=excluded.duration,width=excluded.width,
                 height=excluded.height,codec=excluded.codec,poster=excluded.poster,backdrop=excluded.backdrop,thumb=excluded.thumb,overview=excluded.overview,genres=excluded.genres,
                 size=excluded.size,source_url=excluded.source_url,moved_from=CASE excluded.moved_from WHEN '' THEN items.moved_from ELSE excluded.moved_from END",
                &COLS[3..]
            ),
            params![
                i.path, i.kind, i.title, i.year, i.show, i.season, i.episode, i.artist, i.album, i.platform, i.handle, i.made_at, i.duration, i.width, i.height, i.codec, i.poster, i.backdrop,
                i.thumb, i.overview, i.genres, i.added_at, i.played_at, i.position, i.finished, i.size, i.source_url, i.moved_from
            ],
        )?;
        self.0.query_row("SELECT id FROM items WHERE path=?1", [&i.path], |r| r.get(0))
    }
    pub fn progress(&self, path: &str, pos: f64, finished: bool) {
        let _ = self.0.execute("UPDATE items SET position=?2, finished=?3, played_at=?4 WHERE path=?1", params![path, pos, finished, now()]);
    }
    pub fn set_path(&self, id: i64, path: &str, moved_from: &str) {
        let _ = self.0.execute("UPDATE items SET path=?2, moved_from=?3 WHERE id=?1", params![id, path, moved_from]);
    }
    /// The file turned up somewhere else: the entry, with its place and pictures, moves with it.
    pub fn rehome(&self, id: i64, path: &str) {
        let _ = self.0.execute("DELETE FROM items WHERE path=?1 AND id<>?2", params![path, id]);
        let _ = self.0.execute("UPDATE items SET path=?2, moved_from='' WHERE id=?1", params![id, path]);
    }
    pub fn remove(&self, id: i64) {
        let _ = self.0.execute("DELETE FROM items WHERE id=?1", [id]);
    }
    pub fn ignore(&self, path: &str) {
        let _ = self.0.execute("INSERT OR IGNORE INTO ignored VALUES(?1)", [path]);
    }
    /// Looked at once and not wanted; not worth reading again unless it changes.
    pub fn skip(&self, path: &str, size: i64) {
        let _ = self.0.execute("DELETE FROM items WHERE path=?1 AND duration=0 AND codec=''", [path]);
        let _ = self.0.execute("INSERT OR REPLACE INTO skipped VALUES(?1,?2)", params![path, size]);
    }
    pub fn skipped(&self) -> std::collections::HashMap<String, i64> {
        let go = || -> R<_> { self.0.prepare("SELECT path,size FROM skipped")?.query_map([], |r| Ok((r.get::<_, String>(0)?.to_lowercase(), r.get(1)?)))?.collect() };
        go().unwrap_or_default()
    }
    pub fn set_added(&self, id: i64, t: i64) {
        let _ = self.0.execute("UPDATE items SET added_at=?2 WHERE id=?1", [id, t]);
    }
    /// Many writes as one.
    pub fn batch(&self, f: impl FnOnce(&Db)) {
        let ok = self.0.execute_batch("BEGIN IMMEDIATE").is_ok();
        f(self);
        if ok {
            let _ = self.0.execute_batch("COMMIT");
        }
    }
    pub fn is_ignored(&self, path: &str) -> bool {
        self.0.query_row("SELECT 1 FROM ignored WHERE path=?1", [path], |_| Ok(())).optional().ok().flatten().is_some()
    }
    pub fn unignore_under(&self, dir: &str) {
        let _ = self.0.execute("DELETE FROM skipped WHERE substr(path,1,length(?1))=?1 COLLATE NOCASE", [dir]);
        let _ = self.0.execute("DELETE FROM ignored WHERE substr(path,1,length(?1))=?1 COLLATE NOCASE", [dir]);
    }
    pub fn settings(&self) -> Settings {
        self.kv("settings").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save_settings(&self, s: &Settings) {
        self.set_kv("settings", &serde_json::to_string(s).unwrap());
    }
    pub fn kv(&self, k: &str) -> Option<String> {
        self.0.query_row("SELECT v FROM kv WHERE k=?1", [k], |r| r.get(0)).optional().ok()?
    }
    pub fn set_kv(&self, k: &str, v: &str) {
        let _ = self.0.execute("INSERT INTO kv VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v", [k, v]);
    }
}

/// Take an item back out of the library, and put its file back where it was.
pub fn undo(db: &Db, id: i64) -> Result<(), String> {
    let Some(i) = db.get(id) else { return Ok(()) };
    let mut home = i.path.clone();
    if !i.moved_from.is_empty() {
        move_file(Path::new(&i.path), Path::new(&i.moved_from))?;
        home = i.moved_from.clone();
        // the folders made for it go too, if nothing else is in them (this never removes a folder with contents)
        for d in Path::new(&i.path).ancestors().skip(1).take(2) {
            let _ = std::fs::remove_dir(d);
        }
    }
    db.ignore(&home);
    db.remove(id);
    Ok(())
}

/// Moves without ever overwriting. Across drives it copies, checks the size, then removes the original.
pub fn move_file(from: &Path, to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err(format!("{} already exists", to.display()));
    }
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    let want = std::fs::metadata(from).map_err(|e| e.to_string())?.len();
    let got = std::fs::copy(from, to).map_err(|e| {
        let _ = std::fs::remove_file(to);
        e.to_string()
    })?;
    if want != got {
        let _ = std::fs::remove_file(to);
        return Err("The copy did not finish".into());
    }
    std::fs::remove_file(from).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn library_is_copied_not_moved() {
        let root = std::env::temp_dir().join(format!("reel-adopt-{}", std::process::id()));
        let (a, b) = (root.join("old"), root.join("new"));
        std::fs::create_dir_all(a.join("art")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("art/x.jpg"), b"pic").unwrap();
        let c = Connection::open(a.join("library.db")).unwrap();
        c.execute_batch(SCHEMA).unwrap();
        let db = Db(c);
        let art = a.join("art").join("x.jpg").to_string_lossy().into_owned();
        db.put(&Item { path: "C:\\f.mkv".into(), poster: art, position: 90.0, ..Default::default() }).unwrap();
        copy_library(&a, &b).unwrap();
        let n = Db(Connection::open(b.join("library.db")).unwrap());
        let i = n.by_path("C:\\f.mkv").unwrap();
        assert_eq!((i.poster, i.position), (b.join("art").join("x.jpg").to_string_lossy().into_owned(), 90.0));
        assert!(b.join("art/x.jpg").exists() && a.join("art/x.jpg").exists() && db.all().len() == 1);
        n.rehome(i.id, "D:\\g.mkv");
        assert!(n.by_path("D:\\g.mkv").is_some_and(|x| x.position == 90.0));
        drop((db, n));
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn dates_round_trip() {
        assert_eq!(date(unix(2026, 12, 24)), "24 Dec 2026");
        assert_eq!(date(unix(2024, 2, 29) + 86399), "29 Feb 2024");
        assert_eq!(unix(1970, 1, 1), 0);
    }
}
