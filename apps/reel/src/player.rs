//! Playback state on top of the engine: queue, tracks, resume, sound shaping, hover previews.
use crate::db::Settings;
use crate::mpv::{Event, Mpv, ProcLoader};
use crate::probe::{Prober, ext, is_audio, is_media};
use eframe::egui::{self, Context};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

#[derive(Clone, Default)]
pub struct Track {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub detail: String,
    pub on: bool,
    /// language by name, empty if the file does not say
    pub lang: String,
    pub forced: bool,
    /// subtitle file this came from, if it is not inside the video
    pub file: String,
}
#[derive(Default)]
pub struct Told {
    pub loaded: bool,
    pub ended: bool,
    pub failed: Option<String>,
}

pub struct Player {
    pub mpv: Mpv,
    pub queue: Vec<String>,
    pub at: usize,
    pub path: String,
    pub active: bool,
    pub loaded: bool,
    pub pos: f64,
    pub dur: f64,
    pub paused: bool,
    pub waiting: bool,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub title: String,
    pub tracks: Vec<Track>,
    pub chapters: Vec<(f64, String)>,
    pub tags: HashMap<String, String>,
    pub has_video: bool,
    pub cover: bool,
    pub size: (f64, f64),
    /// picture edges inside the window: left, top, right, bottom (px)
    pub margins: [f32; 4],
    pub buffered: f64,
    pub hwdec: String,
    pub level: f32,
    pub ab: (Option<f64>, Option<f64>),
    pub sub_delay: f64,
    pub audio_delay: f64,
    pub explicit_queue: bool,
    /// what the file name alone says, for files outside the library
    pub guess: crate::db::Item,
    preview: Option<Preview>,
}

pub const BANDS: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
pub const PRESETS: [(&str, [f32; 10]); 7] = [
    ("Flat", [0.0; 10]),
    ("Bass", [7.0, 6.0, 4.5, 2.5, 0.5, 0.0, 0.0, 0.0, 0.5, 1.0]),
    ("Vocal", [-3.0, -2.5, -1.5, 0.5, 3.0, 4.0, 4.0, 2.5, 0.5, -1.0]),
    ("Treble", [0.0, 0.0, 0.0, 0.0, 0.5, 1.5, 3.0, 4.5, 6.0, 6.5]),
    ("Night", [-6.0, -4.5, -2.0, 0.0, 1.5, 2.5, 2.5, 1.5, -0.5, -2.0]),
    ("Cinema", [4.5, 3.5, 1.5, -0.5, 0.5, 1.5, 2.5, 2.5, 3.0, 2.0]),
    ("Loud", [5.0, 3.5, 0.5, -1.0, -1.5, 0.0, 1.5, 3.0, 4.5, 5.0]),
];

impl Player {
    pub fn new(ctx: &Context, loader: ProcLoader, cfg: &Settings) -> Result<Self, String> {
        let shots = std::env::var("USERPROFILE").unwrap_or_default() + "\\Pictures\\Reel";
        let mut mpv = Mpv::new(&[
            ("vo", "libmpv"),
            ("config", "no"),
            ("terminal", "no"),
            ("idle", "yes"),
            ("keep-open", "yes"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("osc", "no"),
            ("osd-level", "0"),
            ("ytdl", "yes"),
            ("ytdl-format", "bestvideo[height<=?2160]+bestaudio/best"),
            // scripts bundled inside media, or beside it, never run
            ("load-scripts", "no"),
            ("access-references", "yes"),
            ("hwdec", if cfg.hwdec { "auto-safe" } else { "no" }),
            // test runs make no sound
            ("ao", if crate::testing() { "null" } else { "" }),
            ("scale", "spline36"),
            ("dscale", "mitchell"),
            ("correct-downscaling", "yes"),
            ("deband", "yes"),
            ("sub-auto", "fuzzy"),
            // captions.rs decides; on its own the engine only picks lines meant for everybody
            ("subs-with-matching-audio", "forced"),
            ("sub-font", "Segoe UI Semibold"),
            ("sub-border-size", "2.4"),
            ("sub-shadow-offset", "1"),
            ("audio-display", "embedded-first"),
            ("audio-pitch-correction", "yes"),
            ("volume-max", "200"),
            ("audio-client-name", "Reel"),
            ("screenshot-directory", &shots),
            ("screenshot-template", "%F %P"),
            ("screenshot-format", "png"),
            // raw and 4K masters run at a gigabit and more: room for a second or two of them
            ("demuxer-max-bytes", "400MiB"),
            ("vd-queue-enable", "yes"),
            ("ad-queue-enable", "yes"),
            ("demuxer-max-back-bytes", "48MiB"),
            ("slang", &cfg.sub_lang),
            ("alang", &cfg.audio_lang),
            ("sub-font-size", &cfg.sub_size.to_string()),
            ("log-file", &std::env::var("REEL_LOG").unwrap_or_default()),
        ])?;
        let (a, b) = (ctx.clone(), ctx.clone());
        mpv.on_wake(move || a.request_repaint());
        mpv.init_gl(loader, move || b.request_repaint())?;
        for p in [
            "time-pos", "duration", "pause", "paused-for-cache", "seeking", "volume", "mute", "speed", "track-list", "chapter-list", "media-title", "metadata", "dwidth", "dheight", "eof-reached", "osd-dimensions",
            "demuxer-cache-time", "hwdec-current", "sub-delay", "audio-delay", "af-metadata/lvl", "ab-loop-a", "ab-loop-b",
        ] {
            mpv.observe(p);
        }
        mpv.set("volume", &cfg.volume.to_string());
        let p = Player {
            mpv,
            queue: vec![],
            at: 0,
            path: String::new(),
            active: false,
            loaded: false,
            pos: 0.0,
            dur: 0.0,
            paused: false,
            waiting: false,
            volume: cfg.volume,
            muted: false,
            speed: 1.0,
            title: String::new(),
            tracks: vec![],
            chapters: vec![],
            tags: HashMap::new(),
            has_video: false,
            cover: false,
            size: (0.0, 0.0),
            margins: [0.0; 4],
            buffered: 0.0,
            hwdec: String::new(),
            level: 0.0,
            ab: (None, None),
            sub_delay: 0.0,
            audio_delay: 0.0,
            explicit_queue: false,
            guess: Default::default(),
            preview: None,
        };
        p.sound(cfg);
        Ok(p)
    }

    /// Open files, folders, playlists or addresses. One file brings its folder along as the queue.
    pub fn open(&mut self, what: &[String]) -> bool {
        let mut list: Vec<String> = vec![];
        for w in what {
            let p = Path::new(w);
            if p.is_dir() {
                list.extend(folder(p, 3));
            } else if matches!(ext(p).as_str(), "m3u" | "m3u8" | "pls") && p.is_file() {
                list.extend(playlist(p));
            } else {
                list.push(w.clone());
            }
        }
        if list.is_empty() {
            return false;
        }
        self.explicit_queue = list.len() > 1;
        self.at = 0;
        if list.len() == 1 && Path::new(&list[0]).is_file() {
            let me = PathBuf::from(&list[0]);
            let mut near = me.parent().map(|d| folder(d, 0)).unwrap_or_default();
            near.retain(|p| is_audio(Path::new(p)) == is_audio(&me));
            if let Some(i) = near.iter().position(|p| p.eq_ignore_ascii_case(&list[0]))
                && near.len() <= 2000
            {
                self.at = i;
                list = near;
            }
        }
        self.queue = list;
        true
    }
    pub fn start(&mut self, from: f64) {
        let Some(p) = self.queue.get(self.at).cloned() else { return };
        crate::mark("asked for");
        self.path = p.clone();
        self.active = true;
        self.loaded = false;
        self.has_video = !is_audio(Path::new(&p));
        self.cover = false;
        (self.pos, self.dur, self.buffered, self.level) = (from, 0.0, 0.0, 0.0);
        self.chapters.clear();
        self.tracks.clear();
        self.tags.clear();
        self.title = name_of(&p);
        self.guess = if p.contains("://") { Default::default() } else { crate::identify::offline(Path::new(&p), "", &HashMap::new(), 0.0, self.has_video) };
        if let Some(v) = &self.preview {
            let _ = v.ask.send(Ask::Quit);
        }
        self.preview = None;
        self.mpv.set("ab-loop-a", "no");
        self.mpv.set("ab-loop-b", "no");
        for (k, v) in [("speed", "1"), ("sub-delay", "0"), ("audio-delay", "0"), ("video-rotate", "0"), ("video-zoom", "0"), ("video-pan-x", "0"), ("video-pan-y", "0"), ("video-aspect-override", "no"), ("panscan", "0"), ("pause", "no"), ("sid", "auto"), ("aid", "auto")] {
            self.mpv.set(k, v);
        }
        if from > 1.0 {
            self.mpv.send(&["loadfile", &p, "replace", "-1", &format!("start={from:.2},hr-seek=no")]);
        } else {
            self.mpv.send(&["loadfile", &p]);
        }
    }
    pub fn stop(&mut self) {
        self.mpv.send(&["stop"]);
        self.active = false;
        self.loaded = false;
        self.preview = None;
        self.path.clear();
    }
    /// Which queue entry comes next, honouring shuffle and repeat. None at the end.
    pub fn next_index(&self, cfg: &Settings, asked: bool) -> Option<usize> {
        let n = self.queue.len();
        if cfg.repeat == 2 && !asked {
            return Some(self.at);
        }
        if cfg.shuffle && n > 1 {
            let r = (crate::db::now() as usize).wrapping_mul(2654435761) ^ (self.pos * 1000.0) as usize ^ self.at.wrapping_mul(40503);
            return Some((self.at + 1 + r % (n - 1)) % n);
        }
        if self.at + 1 < n {
            Some(self.at + 1)
        } else if cfg.repeat == 1 && n > 0 {
            Some(0)
        } else {
            None
        }
    }

    pub fn tick(&mut self) -> Told {
        let mut told = Told::default();
        loop {
            match self.mpv.poll(0.0) {
                Event::None => break,
                Event::Restart => crate::mark("playing"),
                Event::Loaded => {
                    crate::mark("loaded");
                    self.loaded = true;
                    told.loaded = true;
                }
                Event::Failed(e) => {
                    self.loaded = false;
                    told.failed = Some(e);
                }
                Event::Changed(k, v) => {
                    if k == "eof-reached" && v.as_deref() == Some("yes") && self.active {
                        told.ended = true;
                    }
                    self.learn(&k, v);
                }
                _ => {}
            }
        }
        told
    }
    fn learn(&mut self, k: &str, v: Option<String>) {
        let num = || v.as_deref().and_then(|s| s.parse::<f64>().ok());
        let yes = v.as_deref() == Some("yes");
        let json = || v.as_deref().and_then(|s| serde_json::from_str::<Value>(s).ok()).unwrap_or_default();
        match k {
            "time-pos" => self.pos = num().unwrap_or(self.pos),
            "duration" => self.dur = num().unwrap_or(0.0),
            "pause" => self.paused = yes,
            "paused-for-cache" => self.waiting = yes,
            "volume" => self.volume = num().unwrap_or(100.0),
            "mute" => self.muted = yes,
            "speed" => self.speed = num().unwrap_or(1.0),
            "sub-delay" => self.sub_delay = num().unwrap_or(0.0),
            "audio-delay" => self.audio_delay = num().unwrap_or(0.0),
            "ab-loop-a" => self.ab.0 = num(),
            "ab-loop-b" => self.ab.1 = num(),
            "media-title" => {
                if let Some(t) = v.filter(|t| !t.is_empty()) {
                    self.title = if self.path.starts_with("http") || !self.path.ends_with(&t) { t } else { name_of(&self.path) }
                }
            }
            "dwidth" => self.size.0 = num().unwrap_or(0.0),
            "dheight" => self.size.1 = num().unwrap_or(0.0),
            "demuxer-cache-time" => self.buffered = num().unwrap_or(0.0),
            "hwdec-current" => self.hwdec = v.unwrap_or_default(),
            "osd-dimensions" => {
                let j = json();
                let g = |k: &str| j[k].as_f64().unwrap_or(0.0) as f32;
                self.margins = [g("ml"), g("mt"), g("mr"), g("mb")];
            }
            "metadata" => self.tags = json().as_object().map(|m| m.iter().map(|(k, v)| (k.to_lowercase(), v.as_str().unwrap_or_default().to_string())).collect()).unwrap_or_default(),
            "af-metadata/lvl" => {
                let db = json()["lavfi.astats.Overall.RMS_level"].as_str().and_then(|s| s.parse::<f32>().ok()).unwrap_or(-60.0);
                self.level += (((db + 38.0) / 30.0).clamp(0.0, 1.0) - self.level) * 0.35;
            }
            "chapter-list" => self.chapters = json().as_array().into_iter().flatten().map(|c| (c["time"].as_f64().unwrap_or(0.0), c["title"].as_str().unwrap_or_default().to_string())).collect(),
            "track-list" => {
                let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
                self.tracks = json()
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|t| {
                        let (lang, title) = (language(&s(&t["lang"])), s(&t["title"]));
                        let known = lang.clone();
                        let name = match (lang.is_empty(), title.is_empty()) {
                            (true, true) => format!("Track {}", t["id"]),
                            (false, true) => lang,
                            (true, false) => title,
                            (false, false) if title.to_lowercase().contains(&lang.to_lowercase()) => title,
                            _ if !s(&t["external-filename"]).is_empty() => title,
                            _ => format!("{lang}, {title}"),
                        };
                        let ch = t["demux-channel-count"].as_i64().map(|c| match c { 1 => "Mono".into(), 2 => "Stereo".into(), 6 => "5.1".into(), 8 => "7.1".into(), n => format!("{n} ch") }).unwrap_or_default();
                        Track { id: t["id"].as_i64().unwrap_or(0), kind: s(&t["type"]), name, detail: format!("{} {ch}", codec(&s(&t["codec"]))).trim().into(), on: t["selected"] == true, lang: known, forced: t["forced"] == true, file: s(&t["external-filename"]) }
                    })
                    .collect();
                let (mut film, mut art) = (false, false);
                for t in json().as_array().into_iter().flatten().filter(|t| t["type"] == "video") {
                    if t["albumart"] == true { art = true } else { film = true }
                }
                if self.loaded || film || art {
                    (self.has_video, self.cover) = (film, art);
                }
            }
            _ => {}
        }
    }

    pub fn toggle(&self) {
        // at the very end, play means play again
        if self.paused && self.dur > 0.0 && self.pos >= self.dur - 0.25 {
            self.mpv.send(&["seek", "0", "absolute"]);
        }
        self.mpv.send(&["cycle", "pause"]);
    }
    pub fn seek(&mut self, t: f64, exact: bool) {
        self.pos = t.clamp(0.0, self.dur.max(0.0));
        self.mpv.send(&["seek", &format!("{:.3}", self.pos), if exact { "absolute+exact" } else { "absolute+keyframes" }]);
    }
    pub fn skip(&self, d: f64) {
        self.mpv.send(&["seek", &d.to_string(), "relative+exact"]);
    }
    pub fn set_volume(&mut self, v: f64) {
        self.volume = v.clamp(0.0, 200.0);
        self.mpv.set("volume", &format!("{:.1}", self.volume));
        if self.muted && v > 0.0 {
            self.mpv.set("mute", "no");
        }
    }
    pub fn set_speed(&self, s: f64) {
        self.mpv.set("speed", &format!("{:.2}", s.clamp(0.1, 8.0)));
    }
    /// Equaliser, levelling, and the meter that lets the room breathe with the music.
    pub fn sound(&self, cfg: &Settings) {
        let mut af: Vec<String> = vec![];
        if cfg.eq_on && cfg.eq.iter().any(|g| g.abs() > 0.05) {
            let top = cfg.eq.iter().cloned().fold(0.0, f32::max);
            let b: Vec<String> = BANDS.iter().zip(cfg.eq).filter(|(_, g)| g.abs() > 0.05).map(|(f, g)| format!("equalizer=f={f}:t=o:w=1:g={g:.1}")).collect();
            // leave headroom so boosts do not clip
            af.push(format!("lavfi=[volume={:.1}dB,{}]", -top * 0.6, b.join(",")));
        }
        if cfg.normalize {
            af.push("lavfi=[dynaudnorm=f=250:g=31:p=0.95:m=6]".into());
        }
        af.push("@lvl:lavfi=[astats=metadata=1:reset=1:measure_perchannel=none:measure_overall=RMS_level]".into());
        self.mpv.set("af", &af.join(","));
    }

    // -------------------------------------------------- hover previews
    pub fn preview(&mut self, ctx: &Context, t: f64) -> Option<egui::TextureHandle> {
        if !self.has_video || self.dur < 5.0 || self.path.contains("://") {
            return None;
        }
        let v = self.preview.get_or_insert_with(|| Preview::new(ctx.clone(), self.path.clone()));
        let n = (self.dur / 2.0).clamp(20.0, 240.0);
        let k = (t / self.dur * n).round() as i32;
        while let Ok((k, w, h, px)) = v.got.try_recv() {
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
            v.have.insert(k, ctx.load_texture(format!("pv{k}"), img, egui::TextureOptions::LINEAR));
        }
        if !v.have.contains_key(&k) && v.last != k {
            v.last = k;
            let _ = v.ask.send(Ask::At(k, k as f64 / n * self.dur));
        }
        // nearest one we already have, so the bubble is never empty while scrubbing
        v.have.iter().min_by_key(|(a, _)| (**a - k).abs()).map(|(_, t)| t.clone())
    }
}

enum Ask {
    Quit,
    At(i32, f64),
}
struct Preview {
    ask: Sender<Ask>,
    got: Receiver<(i32, usize, usize, Vec<u8>)>,
    have: HashMap<i32, egui::TextureHandle>,
    last: i32,
}
impl Preview {
    fn new(ctx: Context, path: String) -> Self {
        let (ask, jobs) = channel();
        let (done, got) = channel();
        std::thread::spawn(move || {
            let Ok(p) = Prober::new() else { return };
            if !p.load(Path::new(&path)) {
                return;
            }
            // take the first frame out of the way, so the next one is the one asked for
            p.frame(None, 64, 3.0);
            while let Ok(mut j) = jobs.recv() {
                // only the newest place matters
                while let Ok(n) = jobs.try_recv() {
                    j = n;
                }
                let Ask::At(k, t) = j else { return };
                if let Some((w, h, px)) = p.frame(Some(t), 232, 2.0) {
                    if done.send((k, w, h, px)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
        });
        Preview { ask, got, have: HashMap::new(), last: -1 }
    }
}

pub fn name_of(p: &str) -> String {
    if p.contains("://") {
        return p.to_string();
    }
    Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(p.into())
}
/// Media in a folder, in the order a person would count them.
pub fn folder(d: &Path, depth: usize) -> Vec<String> {
    let (mut files, mut dirs) = (vec![], vec![]);
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        // the listing already knows what is a folder; asking again for each file is slow in a big one
        if e.file_type().is_ok_and(|t| t.is_dir()) { dirs.push(p) } else if is_media(&p) && crate::probe::looks_like_media(&p) { files.push(p.to_string_lossy().into_owned()) }
    }
    files.sort_by(|a, b| natural(a, b));
    if depth > 0 {
        dirs.sort();
        dirs.iter().for_each(|d| files.extend(folder(d, depth - 1)));
    }
    files
}
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    fn key(s: &str) -> Vec<(u64, String)> {
        let mut v = vec![];
        let (mut n, mut t) = (String::new(), String::new());
        for c in s.to_lowercase().chars() {
            if c.is_ascii_digit() {
                n.push(c);
            } else {
                if !n.is_empty() {
                    v.push((n.parse().unwrap_or(u64::MAX), std::mem::take(&mut t)));
                    n.clear();
                }
                t.push(c);
            }
        }
        v.push((n.parse().unwrap_or(0), t));
        v
    }
    let (ka, kb) = (key(a), key(b));
    for (x, y) in ka.iter().zip(&kb) {
        let o = x.1.cmp(&y.1).then(x.0.cmp(&y.0));
        if o.is_ne() {
            return o;
        }
    }
    ka.len().cmp(&kb.len())
}
fn playlist(p: &Path) -> Vec<String> {
    let raw = std::fs::read(p).unwrap_or_default();
    let base = p.parent().unwrap_or(Path::new(""));
    let t = String::from_utf8_lossy(&raw).trim_start_matches('\u{feff}').to_string();
    if t.contains("#EXT-X-") {
        return vec![p.to_string_lossy().into_owned()]; // a stream manifest, not a list of files
    }
    t.lines()
        .map(str::trim)
        .filter_map(|l| if l.to_lowercase().starts_with("file") { l.split_once('=').map(|x| x.1) } else if l.is_empty() || l.starts_with(['#', '[']) || l.contains('=') && ext(p) == "pls" { None } else { Some(l) })
        // a playlist can come from anywhere: it may name streams, not the engine's internal addresses
        .filter(|l| match l.split_once("://") {
            Some((s, _)) => ["http", "https", "rtsp", "rtmp", "rtmps", "rtp", "udp", "ftp", "mms", "mmsh", "srt"].contains(&s.to_lowercase().as_str()),
            None => true,
        })
        .map(|l| if l.contains("://") { l.to_string() } else { base.join(l).to_string_lossy().into_owned() })
        .collect()
}
pub fn language(code: &str) -> String {
    let c = code.split('-').next().unwrap_or("").to_lowercase();
    let n = match c.as_str() {
        "en" | "eng" => "English",
        "es" | "spa" => "Spanish",
        "fr" | "fre" | "fra" => "French",
        "de" | "ger" | "deu" => "German",
        "it" | "ita" => "Italian",
        "pt" | "por" => "Portuguese",
        "ja" | "jpn" => "Japanese",
        "ko" | "kor" => "Korean",
        "zh" | "chi" | "zho" => "Chinese",
        "ru" | "rus" => "Russian",
        "ar" | "ara" => "Arabic",
        "hi" | "hin" => "Hindi",
        "nl" | "dut" | "nld" => "Dutch",
        "sv" | "swe" => "Swedish",
        "no" | "nor" | "nb" | "nob" => "Norwegian",
        "da" | "dan" => "Danish",
        "fi" | "fin" => "Finnish",
        "pl" | "pol" => "Polish",
        "tr" | "tur" => "Turkish",
        "he" | "heb" => "Hebrew",
        "el" | "gre" | "ell" => "Greek",
        "cs" | "cze" | "ces" => "Czech",
        "hu" | "hun" => "Hungarian",
        "ro" | "rum" | "ron" => "Romanian",
        "uk" | "ukr" => "Ukrainian",
        "vi" | "vie" => "Vietnamese",
        "th" | "tha" => "Thai",
        "id" | "ind" => "Indonesian",
        "und" | "" => "",
        o => return o.to_uppercase(),
    };
    n.into()
}
pub fn codec(c: &str) -> String {
    match c {
        "h264" => "H.264".into(),
        "hevc" => "HEVC".into(),
        "av1" => "AV1".into(),
        "vp9" => "VP9".into(),
        "vp8" => "VP8".into(),
        "mpeg2video" => "MPEG-2".into(),
        "mpeg4" => "MPEG-4".into(),
        "eac3" => "Dolby Digital+".into(),
        "ac3" => "Dolby Digital".into(),
        "truehd" => "TrueHD".into(),
        "subrip" => "SRT".into(),
        "hdmv_pgs_subtitle" => "PGS".into(),
        "dvd_subtitle" => "VobSub".into(),
        c if c.starts_with("pcm") => "PCM".into(),
        c => c.to_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_like_a_person() {
        let mut v = vec!["ep10.mkv", "ep2.mkv", "ep1.mkv"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["ep1.mkv", "ep2.mkv", "ep10.mkv"]);
    }
}
