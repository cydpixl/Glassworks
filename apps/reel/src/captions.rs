//! Finds the best captions by itself. In order: what the file already carries (chosen in app.rs), the best match
//! online checked against the actual speech and re-timed, timed lyrics for songs, and last, listening and writing them here.
use crate::db::{Item, data_dir};
use crate::identify::{alike, encode, get_json, http};
use crate::mpv::{Event, Mpv};
use eframe::egui::Context;
use serde_json::Value;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub from: f64,
    pub to: f64,
    pub text: String,
}
#[derive(Clone)]
pub struct Want {
    pub path: String,
    pub item: Item,
    pub video: bool,
    pub dur: f64,
    pub pos: f64,
    pub fps: f64,
    /// audio track that is playing
    pub aid: String,
    /// two letters
    pub lang: String,
    pub online: bool,
    pub listen: bool,
    /// matches already tried and turned down
    pub skip: Vec<String>,
}
pub enum Tell {
    Status(String),
    /// captions to show; the file may keep growing while `more` is true
    Ready { file: PathBuf, label: String, id: String, more: bool },
    Lyrics(Vec<Cue>),
    /// nothing found, and the listening part is not here yet
    NeedEar,
    Nothing(String),
    EarReady,
}
pub struct Finder {
    pub path: String,
    pub rx: Receiver<Tell>,
    stop: Arc<AtomicBool>,
}
impl Drop for Finder {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}
struct Out(Sender<Tell>, Context, Arc<AtomicBool>);
impl Out {
    fn say(&self, t: Tell) {
        let _ = self.0.send(t);
        self.1.request_repaint();
    }
    fn status(&self, s: impl Into<String>) {
        self.say(Tell::Status(s.into()));
    }
    fn stopped(&self) -> bool {
        self.2.load(Relaxed)
    }
}
fn run(ctx: &Context, path: String, f: impl FnOnce(&Out) + Send + 'static) -> Finder {
    let (tx, rx) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let o = Out(tx, ctx.clone(), stop.clone());
    std::thread::spawn(move || f(&o));
    Finder { path, rx, stop }
}
pub fn find(ctx: &Context, w: Want) -> Finder {
    run(ctx, w.path.clone(), move |o| {
        if !w.video {
            o.status("Looking for lyrics");
            return match lyrics(&w) {
                Some(c) => o.say(Tell::Lyrics(c)),
                None => o.say(Tell::Nothing("No timed lyrics for this song".into())),
            };
        }
        if w.path.contains("://") {
            return o.say(Tell::Nothing("No captions came with this stream".into()));
        }
        if w.online && matches!(w.item.kind.as_str(), "movie" | "episode") {
            o.status("Looking for captions");
            match online(&w, o) {
                Some((file, label, id)) => return o.say(Tell::Ready { file, label, id, more: false }),
                None if o.stopped() => return,
                None => {}
            }
        }
        if !w.listen {
            return o.say(Tell::Nothing("No captions found".into()));
        }
        if !ear_ready() {
            return o.say(Tell::NeedEar);
        }
        if let Err(e) = listen(&w, o)
            && !o.stopped()
        {
            o.say(Tell::Nothing(e));
        }
    })
}
/// Downloads the listening part. Only ever started by the user.
pub fn get_ear(ctx: &Context, path: String) -> Finder {
    run(ctx, path, |o| match fetch_ear(o) {
        Ok(_) => o.say(Tell::EarReady),
        Err(_) if o.stopped() => {}
        Err(e) => o.say(Tell::Nothing(e)),
    })
}

fn slot(w: &Want, ext: &str) -> PathBuf {
    let d = data_dir().join("captions");
    let _ = std::fs::create_dir_all(&d);
    let size = std::fs::metadata(&w.path).map(|m| m.len()).unwrap_or(0);
    let h = format!("{}|{size}", w.path.to_lowercase()).bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    d.join(format!("{h:016x}.{}.{ext}", w.lang))
}
/// What was found last time for this very file.
pub fn remembered(w: &Want) -> Option<(PathBuf, String)> {
    let f = slot(w, "srt");
    let label = std::fs::read_to_string(slot(w, "txt")).ok()?;
    f.exists().then_some((f, label))
}
fn remember(w: &Want, label: &str) {
    let _ = std::fs::write(slot(w, "txt"), label);
}

// ------------------------------------------------------------ reading caption files

macro_rules! re {
    ($s:expr) => {{
        static R: std::sync::OnceLock<regex_lite::Regex> = std::sync::OnceLock::new();
        R.get_or_init(|| regex_lite::Regex::new($s).unwrap())
    }};
}
/// SRT and WebVTT.
pub fn read_srt(t: &str) -> Vec<Cue> {
    let time = re!(r"(?:(\d+):)?(\d\d?):(\d\d)[,.](\d{1,3})\s*-->\s*(?:(\d+):)?(\d\d?):(\d\d)[,.](\d{1,3})");
    let mut out: Vec<Cue> = vec![];
    let mut open = false;
    for l in t.trim_start_matches('\u{feff}').lines() {
        let l = l.trim();
        if let Some(c) = time.captures(l) {
            let n = |i: usize| c.get(i).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(0.0);
            let ms = |i: usize| c.get(i).and_then(|m| format!("0.{}", m.as_str()).parse::<f64>().ok()).unwrap_or(0.0);
            out.push(Cue { from: n(1) * 3600.0 + n(2) * 60.0 + n(3) + ms(4), to: n(5) * 3600.0 + n(6) * 60.0 + n(7) + ms(8), text: String::new() });
            open = true;
        } else if l.is_empty() {
            open = false;
        } else if open && let Some(c) = out.last_mut() {
            if !c.text.is_empty() {
                c.text.push('\n');
            }
            c.text += l;
        }
    }
    out.retain(|c| !c.text.is_empty() && c.to > c.from);
    out
}
/// Adverts people paste into subtitle files.
fn advert(t: &str) -> bool {
    re!(r"(?i)(www\.|https?://|[a-z0-9]\.(com|net|org|info|tv|io)\b|opensubtitles|podnapisi|addic7ed|subscene|yify|yts\b|subtitles? (by|downloaded)|sync(ed)? (and|&) correct|resync|encoded by|ripped by|advertise your|support us and become)").is_match(t)
}
pub fn write_srt(f: &Path, cues: &[Cue]) -> std::io::Result<()> {
    let t = |s: f64| {
        let ms = (s.max(0.0) * 1000.0).round() as u64;
        format!("{:02}:{:02}:{:02},{:03}", ms / 3600000, ms / 60000 % 60, ms / 1000 % 60, ms % 1000)
    };
    let s: String = cues.iter().enumerate().map(|(i, c)| format!("{}\n{} --> {}\n{}\n\n", i + 1, t(c.from), t(c.to), c.text)).collect();
    // never leave a half-written file for the player to read
    let tmp = f.with_extension("part");
    std::fs::write(&tmp, s)?;
    std::fs::rename(tmp, f)
}
pub fn read_lrc(t: &str, dur: f64) -> Vec<Cue> {
    let tag = re!(r"\[(\d+):(\d\d(?:\.\d+)?)\]");
    let mut out: Vec<Cue> = vec![];
    for l in t.lines() {
        let words = tag.replace_all(l, "");
        let words = re!(r"<\d+:\d\d(\.\d+)?>").replace_all(&words, "").trim().to_string();
        for c in tag.captures_iter(l) {
            out.push(Cue { from: c[1].parse::<f64>().unwrap_or(0.0) * 60.0 + c[2].parse::<f64>().unwrap_or(0.0), to: 0.0, text: words.clone() });
        }
    }
    out.sort_by(|a, b| a.from.total_cmp(&b.from));
    let next: Vec<f64> = out.iter().skip(1).map(|c| c.from).chain([dur.max(out.last().map_or(0.0, |c| c.from + 5.0))]).collect();
    out.iter_mut().zip(next).for_each(|(c, n)| c.to = n);
    out
}

// ------------------------------------------------------------ songs

fn lyrics(w: &Want) -> Option<Vec<Cue>> {
    // a .lrc beside the song wins
    if let Ok(t) = std::fs::read_to_string(Path::new(&w.path).with_extension("lrc")) {
        let c = read_lrc(&t, w.dur);
        if c.len() > 2 {
            return Some(c);
        }
    }
    let kept = slot(w, "lrc");
    if let Ok(t) = std::fs::read_to_string(&kept) {
        return Some(read_lrc(&t, w.dur));
    }
    if !w.online || w.item.artist.is_empty() || w.item.title.is_empty() {
        return None;
    }
    let bare = |s: &str| re!(r"(?i)\s*[\(\[]?\b(feat|ft|featuring)\b.*$").replace(s, "").trim().to_string();
    let (title, artist) = (bare(&w.item.title), bare(&w.item.artist));
    let v = get_json(&format!("https://lrclib.net/api/search?track_name={}&artist_name={}", encode(&title), encode(&artist)))?;
    let off = |r: &Value| (r["duration"].as_f64().unwrap_or(0.0) - w.dur).abs();
    let best = v
        .as_array()?
        .iter()
        // a different cut of the song has different timing, so the length must agree
        .filter(|r| r["syncedLyrics"].as_str().is_some_and(|s| s.len() > 40) && off(r) < 3.5 && alike(&title, &bare(r["trackName"].as_str().unwrap_or_default())) > 0.7)
        .min_by(|a, b| off(a).total_cmp(&off(b)))?;
    let t = best["syncedLyrics"].as_str()?;
    let _ = std::fs::write(kept, t);
    Some(read_lrc(t, w.dur))
}

// ------------------------------------------------------------ films and shows

fn three(l: &str) -> &'static [&'static str] {
    match l {
        "es" => &["spa", "spl"],
        "fr" => &["fre", "fra"],
        "de" => &["ger", "deu"],
        "it" => &["ita"],
        "pt" => &["pob", "por"],
        "ja" => &["jpn"],
        "ko" => &["kor"],
        "zh" => &["zhe", "chi", "zht"],
        "ar" => &["ara"],
        "hi" => &["hin"],
        _ => &["eng"],
    }
}
fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1).map(String::from).collect()
}
/// Discs, streams and broadcasts are cut differently, which is what throws captions out of step.
fn source(s: &str) -> u8 {
    let s = s.to_lowercase();
    let has = |l: &[&str]| l.iter().any(|x| s.contains(x));
    if has(&["bluray", "blu-ray", "brrip", "bdrip", "bdremux", "remux", "uhd"]) {
        1
    } else if has(&["web-dl", "webrip", "webdl", "web.", "web ", "amzn", "nflx"]) {
        2
    } else if has(&["hdtv", "pdtv", "dsr"]) {
        3
    } else if has(&["dvd"]) {
        4
    } else {
        0
    }
}
/// How well a listing suits the file, before anyone has looked at the timing.
pub fn suits(file: &str, fps: f64, r: &Value) -> f64 {
    let name = format!("{} {}", r["subtitleFileName"].as_str().unwrap_or_default(), r["movieReleaseName"].as_str().unwrap_or_default());
    let (a, b) = (words(file), words(&name));
    let mut s = 30.0 * a.iter().filter(|w| b.contains(w)).count() as f64 / a.len().max(1) as f64;
    let group = r["releaseGroup"].as_str().unwrap_or_default().to_lowercase();
    if group.len() > 2 && a.contains(&group) {
        s += 40.0;
    }
    match (source(file), source(&name)) {
        (0, _) | (_, 0) => {}
        (x, y) if x == y => s += 20.0,
        _ => s -= 10.0,
    }
    let f = r["fpsMilli"].as_f64().unwrap_or(0.0) / 1000.0;
    if f > 1.0 && fps > 1.0 {
        s += if (f - fps).abs() < 0.05 { 8.0 } else { -4.0 };
    }
    let low = name.to_lowercase();
    if ["forced", "signs", "commentary", "machine", "google"].iter().any(|x| low.contains(x)) {
        s -= 40.0;
    }
    if ["hearing impaired", "sdh", ".hi.", "(hi)"].iter().any(|x| low.contains(x)) {
        s -= 3.0;
    }
    s
}
fn online(w: &Want, o: &Out) -> Option<(PathBuf, String, String)> {
    let imdb = crate::identify::imdb(&w.item)?;
    let url = if w.item.kind == "episode" {
        format!("https://opensubtitles-v3.strem.io/subtitles/series/{imdb}:{}:{}.json", w.item.season, w.item.episode)
    } else {
        format!("https://opensubtitles-v3.strem.io/subtitles/movie/{imdb}.json")
    };
    let v = get_json(&url)?;
    let file = Path::new(&w.path).file_stem()?.to_string_lossy().into_owned();
    let langs = three(&w.lang);
    let id = |r: &Value| r["id"].as_str().map(String::from).unwrap_or_else(|| r["id"].to_string());
    let mut list: Vec<(f64, &Value)> = v["subtitles"].as_array()?.iter().filter(|r| r["lang"].as_str().is_some_and(|l| langs.contains(&l)) && !w.skip.contains(&id(r))).map(|r| (suits(&file, w.fps, r), r)).collect();
    list.sort_by(|a, b| b.0.total_cmp(&a.0));
    if list.is_empty() || o.stopped() {
        return None;
    }
    let mut got: Vec<(f64, &Value, Vec<Cue>)> = vec![];
    for (s, r) in list.into_iter().take(12) {
        if got.len() >= 5 || o.stopped() {
            break;
        }
        let Some(mut c) = fetch(r["url"].as_str().unwrap_or_default()) else { continue };
        c.retain(|c| !advert(&c.text));
        // half a film, two discs in one, or a different cut
        let end = c.last().map_or(0.0, |c| c.to);
        if c.len() < 12 || w.dur > 0.0 && (end > w.dur * 1.12 + 60.0 || end < w.dur * 0.55) {
            continue;
        }
        got.push((s, r, c));
    }
    if got.is_empty() || o.stopped() {
        return None;
    }
    o.status("Checking the timing");
    let heard = hear(w, o);
    let mut best: Option<(f64, &Value, Vec<Cue>, Option<Fit>)> = None;
    for (s, r, c) in got {
        let fit = heard.as_ref().and_then(|h| fit(h, &c));
        let total = s + fit.as_ref().map_or(0.0, |f| f.score * 150.0);
        if best.as_ref().is_none_or(|b| total > b.0) {
            best = Some((total, r, c, fit));
        }
    }
    let (_, r, mut cues, fit) = best?;
    let moved = fit.as_ref().is_some_and(|f| f.offset.abs() > 0.15 || f.scale != 1.0);
    if let Some(f) = fit.as_ref().filter(|_| moved) {
        cues.iter_mut().for_each(|c| (c.from, c.to) = (c.from * f.scale + f.offset, c.to * f.scale + f.offset));
        cues.retain(|c| c.to > 0.0);
    }
    let out = slot(w, "srt");
    write_srt(&out, &cues).ok()?;
    let label = match (&fit, moved) {
        (Some(_), true) => "Online, re-timed to fit",
        (Some(_), false) => "Online, in sync",
        _ => "Online",
    };
    remember(w, label);
    Some((out, label.into(), id(r)))
}
fn fetch(url: &str) -> Option<Vec<Cue>> {
    if !url.starts_with("https://") {
        return None;
    }
    let mut b = vec![];
    http().get(url).call().ok()?.body_mut().as_reader().take(4 << 20).read_to_end(&mut b).ok()?;
    Some(read_srt(&String::from_utf8_lossy(&b)))
}

// ------------------------------------------------------------ hearing

/// Decodes a stretch of the sound to 16 kHz mono, using the same engine that plays it.
fn sound(w: &Want, from: f64, len: f64, o: &Out) -> Option<PathBuf> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let out = std::env::temp_dir().join(format!("reel-{}-{}.wav", std::process::id(), N.fetch_add(1, Relaxed)));
    let (f, st, ln) = (out.to_string_lossy().into_owned(), format!("{from:.2}"), format!("{len:.2}"));
    let m = Mpv::new(&[
        ("config", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("terminal", "no"),
        ("idle", "yes"),
        ("vo", "null"),
        ("vid", "no"),
        ("sid", "no"),
        ("sub-auto", "no"),
        ("aid", if w.aid.is_empty() { "auto" } else { &w.aid }),
        ("ao", "pcm"),
        ("ao-pcm-file", &f),
        ("ao-pcm-waveheader", "yes"),
        ("audio-samplerate", "16000"),
        ("audio-channels", "mono"),
        ("audio-format", "s16"),
        ("volume", "100"),
        ("demuxer-max-bytes", "32MiB"),
        ("access-references", "no"),
        ("start", &st),
        ("length", &ln),
    ])
    .ok()?;
    m.cmd(&["loadfile", &w.path]).ok()?;
    let end = Instant::now() + Duration::from_secs(180);
    let ok = loop {
        match m.poll(0.1) {
            Event::Eof => break true,
            Event::Failed(_) => break false,
            _ if o.stopped() || Instant::now() > end => break false,
            _ => {}
        }
    };
    drop(m);
    if !ok {
        let _ = std::fs::remove_file(&out);
        return None;
    }
    Some(out)
}
fn wav(f: &Path) -> Vec<i16> {
    let b = std::fs::read(f).unwrap_or_default();
    let at = b.windows(4).take(4096).position(|w| w == b"data").map_or(b.len(), |i| i + 8).min(b.len());
    b[at..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
}
const HZ: f64 = 10.0;
/// How much it sounds like someone is talking, ten times a second, 0 to 1.
fn talking(s: &[i16]) -> Vec<f32> {
    // voices live between 250 and 3500 Hz
    let (mut lo, mut hi, mut prev) = (0.0f32, 0.0f32, 0.0f32);
    let (a, b) = (0.91f32, 0.75f32);
    let db: Vec<f32> = s
        .chunks(1600)
        .map(|c| {
            let e: f32 = c
                .iter()
                .map(|x| {
                    let x = *x as f32 / 32768.0;
                    hi = a * (hi + x - prev);
                    prev = x;
                    lo += b * (hi - lo);
                    lo * lo
                })
                .sum();
            10.0 * (e / c.len() as f32 + 1e-9).log10()
        })
        .collect();
    (0..db.len())
        .map(|i| {
            let mut near = db[i.saturating_sub(120)..(i + 120).min(db.len())].to_vec();
            near.sort_by(f32::total_cmp);
            let (floor, top) = (near[near.len() / 6], near[near.len() * 9 / 10]);
            ((db[i] - floor) / (top - floor).max(9.0)).clamp(0.0, 1.0)
        })
        .collect()
}
/// Three stretches from across the film (or all of something short).
fn hear(w: &Want, o: &Out) -> Option<Vec<(f64, Vec<f32>)>> {
    let len = 200.0;
    let spots: Vec<(f64, f64)> = if w.dur < len * 3.5 { vec![(0.0, w.dur.max(1.0))] } else { [0.14, 0.46, 0.76].iter().map(|k| (w.dur * k, len)).collect() };
    let got: Vec<_> = spots
        .into_iter()
        .filter_map(|(from, len)| {
            let f = sound(w, from, len, o)?;
            let t = talking(&wav(&f));
            let _ = std::fs::remove_file(f);
            (t.len() > 200).then_some((from, t))
        })
        .collect();
    (!got.is_empty()).then_some(got)
}
#[derive(Debug)]
pub struct Fit {
    pub scale: f64,
    pub offset: f64,
    /// agreement between captions and speech, 0 to 1
    pub score: f64,
}
/// Slides (and stretches) the captions until they line up with the talking. None if it never clearly does.
pub fn fit(heard: &[(f64, Vec<f32>)], cues: &[Cue]) -> Option<Fit> {
    const REACH: i64 = 900;
    let end = cues.iter().map(|c| c.to).fold(0.0, f64::max) * 1.05 + 200.0;
    let mut best = (0.0f64, 1.0f64, 0i64);
    let mut still = 0.0;
    let (mut sum, mut sq, mut n) = (0.0, 0.0, 0.0);
    // film, PAL and rounded frame rates
    for scale in [1.0, 25.0 / 23.976, 23.976 / 25.0, 24.0 / 23.976, 23.976 / 24.0, 25.0 / 24.0, 24.0 / 25.0] {
        let mut on = vec![0.0f32; (end * HZ) as usize + 1];
        for c in cues {
            let (a, b) = ((c.from * scale * HZ) as usize, (c.to * scale * HZ) as usize);
            on.iter_mut().take(b).skip(a).for_each(|v| *v = 1.0);
        }
        for off in -REACH..=REACH {
            let (mut sx, mut sy, mut sxx, mut syy, mut sxy, mut m) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
            for (from, t) in heard {
                let base = (from * HZ).round() as i64 - off;
                for (i, x) in t.iter().enumerate() {
                    let y = usize::try_from(base + i as i64).ok().and_then(|k| on.get(k)).copied().unwrap_or(0.0) as f64;
                    let x = *x as f64;
                    sx += x;
                    sy += y;
                    sxx += x * x;
                    syy += y * y;
                    sxy += x * y;
                    m += 1.0;
                }
            }
            let d = ((m * sxx - sx * sx) * (m * syy - sy * sy)).sqrt();
            let r = if d > 1e-6 { (m * sxy - sx * sy) / d } else { 0.0 };
            sum += r;
            sq += r * r;
            n += 1.0;
            if off == 0 && scale == 1.0 {
                still = r;
            }
            if r > best.0 {
                best = (r, scale, off);
            }
        }
    }
    let (mean, sd) = (sum / n, (sq / n - (sum / n).powi(2)).max(1e-9).sqrt());
    // a real match stands far above every wrong position
    if best.0 < 0.18 || (best.0 - mean) / sd < 5.0 {
        return None;
    }
    // no fiddling when it was already as good as right
    if best.0 - still < 0.015 {
        return Some(Fit { scale: 1.0, offset: 0.0, score: still });
    }
    Some(Fit { scale: best.1, offset: best.2 as f64 / HZ, score: best.0 })
}

// ------------------------------------------------------------ writing them ourselves

const PARTS: [(&str, &str, &str, u64); 3] = [
    ("whisper.zip", "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip", "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b", 9_168_428),
    ("voice.bin", "https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin", "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf", 885_098),
    ("words.bin", "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin", "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb", 190_085_487),
];
fn ear_dir() -> PathBuf {
    data_dir().join("listen")
}
fn ear_exe() -> Option<PathBuf> {
    ["whisper-cli.exe", "Release/whisper-cli.exe"].iter().map(|p| ear_dir().join("engine").join(p)).find(|p| p.exists())
}
pub fn ear_ready() -> bool {
    ear_dir().join("ready").exists() && ear_exe().is_some()
}
pub fn remove_ear() {
    let _ = std::fs::remove_dir_all(ear_dir());
}
fn fetch_ear(o: &Out) -> Result<(), String> {
    use sha2::Digest;
    let dir = ear_dir();
    std::fs::create_dir_all(dir.join("engine")).map_err(|e| e.to_string())?;
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(15))).timeout_recv_body(Some(Duration::from_secs(1800))).user_agent("media-player/1.0").build().into();
    let all: u64 = PARTS.iter().map(|p| p.3).sum();
    let mut done = 0u64;
    let mut told = 999;
    let sorry = "The download stopped. Try again when the internet is back.";
    for (name, url, sum, _) in PARTS {
        let to = dir.join(name);
        let tmp = dir.join(format!("{name}.part"));
        let mut r = agent.get(url).call().map_err(|_| sorry)?;
        let mut body = r.body_mut().as_reader();
        let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut h = sha2::Sha256::new();
        let mut b = vec![0u8; 1 << 17];
        loop {
            if o.stopped() {
                return Err("Stopped".into());
            }
            let n = body.read(&mut b).map_err(|_| sorry)?;
            if n == 0 {
                break;
            }
            h.update(&b[..n]);
            f.write_all(&b[..n]).map_err(|e| e.to_string())?;
            done += n as u64;
            let pc = (done * 100 / all).min(100);
            if pc != told {
                told = pc;
                o.status(format!("Downloading, {pc}%"));
            }
        }
        drop(f);
        // exactly the file that was checked when Reel was made, or nothing
        let have: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if have != sum {
            let _ = std::fs::remove_file(&tmp);
            return Err("The download was not the expected file, so it was thrown away".into());
        }
        std::fs::rename(&tmp, &to).map_err(|e| e.to_string())?;
    }
    use std::os::windows::process::CommandExt;
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\tar.exe");
    let ok = std::process::Command::new(tar).arg("-xf").arg(dir.join("whisper.zip")).arg("-C").arg(dir.join("engine")).creation_flags(0x0800_0000).status().is_ok_and(|s| s.success());
    let _ = std::fs::remove_file(dir.join("whisper.zip"));
    if !ok || ear_exe().is_none() {
        return Err("The listening part could not be unpacked".into());
    }
    std::fs::write(dir.join("ready"), "1").map_err(|e| e.to_string())
}
/// Sound effects, and the phrases the model makes up when nobody is speaking.
fn noise(t: &str) -> bool {
    let s = t.trim();
    !s.chars().any(|c| c.is_alphanumeric()) || re!(r"^[\[\(\*♪][^\]\)]*[\]\)\*♪]?$").is_match(s) || re!(r"(?i)^(thanks|thank you) for watching[.!]*$|^(please )?(like and )?subscribe\b.{0,40}$|subtitles by").is_match(s)
}
fn listen(w: &Want, o: &Out) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let exe = ear_exe().ok_or("The listening part is missing")?;
    let dir = ear_dir();
    let out = slot(w, "srt");
    let label = "Written by listening";
    // from where you are to the end, then the part before
    let step = 150.0;
    let start = (w.pos / step).floor() * step;
    let n = (w.dur / step).ceil().max(1.0) as usize;
    let mut spots: Vec<f64> = (0..n).map(|i| i as f64 * step).collect();
    spots.sort_by_key(|s| (*s < start, *s as i64));
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let threads = (cores / 2).clamp(2, 8).to_string();
    let mut cues: Vec<Cue> = vec![];
    let (mut shown, mut heard) = (false, false);
    for (i, from) in spots.iter().enumerate() {
        o.status(if n > 1 { format!("Listening, {}%", i * 100 / n) } else { "Listening".into() });
        let Some(f) = sound(w, *from, step.min(w.dur - from).max(0.5), o) else {
            if o.stopped() {
                return Err("Stopped".into());
            }
            continue;
        };
        heard = true;
        let mut c = std::process::Command::new(&exe);
        c.arg("-m").arg(dir.join("words.bin")).arg("-f").arg(&f).args(["-l", "auto", "-t", &threads, "-ml", "72", "-sow", "-sns", "--vad", "-vm"]).arg(dir.join("voice.bin"));
        // it can turn any language into English, and only English
        if w.lang == "en" {
            c.arg("-tr");
        }
        // below normal priority: the film comes first
        let run = c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).stdin(std::process::Stdio::null()).creation_flags(0x0800_4000).spawn();
        let Ok(mut kid) = run else {
            let _ = std::fs::remove_file(&f);
            return Err("The listening part could not start".into());
        };
        let line = re!(r"^\[(\d+):(\d\d):(\d\d)\.(\d{3}) --> (\d+):(\d\d):(\d\d)\.(\d{3})\]\s*(.*)$");
        let (tx, rx) = channel::<String>();
        let pipe = kid.stdout.take().unwrap();
        std::thread::spawn(move || {
            let mut r = std::io::BufReader::new(pipe);
            let mut b = vec![];
            while r.read_until(b'\n', &mut b).is_ok_and(|n| n > 0) {
                if tx.send(String::from_utf8_lossy(&b).trim().to_string()).is_err() {
                    return;
                }
                b.clear();
            }
        });
        let mut wrote = Instant::now().checked_sub(Duration::from_secs(9)).unwrap_or(Instant::now());
        let mut fresh = false;
        loop {
            if o.stopped() {
                let _ = kid.kill();
                let _ = kid.wait();
                let _ = std::fs::remove_file(&f);
                return Err("Stopped".into());
            }
            let l = rx.recv_timeout(Duration::from_millis(150));
            if let Ok(l) = &l
                && let Some(c) = line.captures(l)
            {
                let n = |i: usize| c[i].parse::<f64>().unwrap_or(0.0);
                let t = |a: usize| n(a) * 3600.0 + n(a + 1) * 60.0 + n(a + 2) + n(a + 3) / 1000.0;
                let q = Cue { from: from + t(1), to: from + t(5), text: c[9].trim().to_string() };
                // the same line over and over is the model stuck, not the speaker
                if !noise(&q.text) && q.to > q.from && !cues.iter().rev().take(2).any(|p| p.text == q.text && (q.from - p.to).abs() < 3.0) {
                    cues.push(q);
                    fresh = true;
                }
            }
            let over = matches!(l, Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
            if fresh && (over || wrote.elapsed() > Duration::from_secs(2)) {
                (wrote, fresh) = (Instant::now(), false);
                let mut all = cues.clone();
                all.sort_by(|a, b| a.from.total_cmp(&b.from));
                write_srt(&out, &phrase(&all)).map_err(|e| e.to_string())?;
                o.say(Tell::Ready { file: out.clone(), label: label.into(), id: String::new(), more: true });
                shown = true;
            }
            if over {
                break;
            }
        }
        let _ = kid.wait();
        let _ = std::fs::remove_file(&f);
    }
    if !shown {
        return Err(if heard { "Nobody seems to be speaking in this" } else { "There is no sound to listen to" }.into());
    }
    remember(w, label);
    o.say(Tell::Ready { file: out, label: label.into(), id: String::new(), more: false });
    Ok(())
}

/// Heard words come in arbitrary lengths. Cut them again where a reader would: at the end of a sentence,
/// at a pause, or evenly when a sentence is long.
fn phrase(cues: &[Cue]) -> Vec<Cue> {
    const MOST: usize = 80;
    let mut words: Vec<(f64, f64, &str)> = vec![];
    for c in cues {
        let n = c.text.chars().count().max(1) as f64;
        let per = (c.to - c.from) / n;
        let mut at = 0.0;
        for w in c.text.split_whitespace() {
            let l = w.chars().count() as f64;
            words.push((c.from + at * per, c.from + (at + l) * per, w));
            at += l + 1.0;
        }
    }
    let mut out: Vec<Cue> = vec![];
    let mut i = 0;
    while i < words.len() {
        // one sentence, or up to the next pause
        let mut j = i;
        while j + 1 < words.len() && !words[j].2.ends_with(['.', '?', '!', '…', '。']) && words[j + 1].0 - words[j].1 < 0.9 {
            j += 1;
        }
        let len: usize = words[i..=j].iter().map(|w| w.2.chars().count() + 1).sum();
        let aim = len / len.div_ceil(MOST).max(1);
        let (mut a, mut run) = (i, 0);
        for k in i..=j {
            run += words[k].2.chars().count() + 1;
            let rest: usize = words[k + 1..=j].iter().map(|w| w.2.chars().count() + 1).sum();
            if k == j || rest > 12 && (run >= aim || run * 10 >= aim * 7 && words[k].2.ends_with([',', ';', ':'])) {
                out.push(Cue { from: words[a].0, to: words[k].1.max(words[a].0 + 0.7), text: words[a..=k].iter().map(|w| w.2).collect::<Vec<_>>().join(" ") });
                (a, run) = (k + 1, 0);
            }
        }
        i = j + 1;
    }
    for k in 1..out.len() {
        let next = out[k].from;
        if out[k - 1].to > next {
            out[k - 1].to = next;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phrases_end_where_sentences_do() {
        let c = |a, b, t: &str| Cue { from: a, to: b, text: t.into() };
        let p = phrase(&[c(0.0, 4.0, "Welcome back. Today we test the"), c(4.0, 5.0, "captions button in"), c(5.0, 6.0, "Reel."), c(9.0, 10.0, "Bye")]);
        assert_eq!(p.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Welcome back.", "Today we test the captions button in Reel.", "Bye"]);
        assert!(p.windows(2).all(|w| w[0].to <= w[1].from));
        let long = "word ".repeat(60);
        assert!(phrase(&[c(0.0, 30.0, &long)]).iter().all(|c| c.text.len() <= 90));
    }
    /// Uneven talking, the way people do it.
    fn talk(n: usize, gap: f64) -> Vec<Cue> {
        let mut t = 5.0;
        (0..n)
            .map(|i| {
                let r = ((i * 7919 + 13) % 101) as f64 / 101.0;
                let len = 1.0 + 2.6 * r;
                let c = Cue { from: t, to: t + len, text: "x".into() };
                t += len + 0.4 + gap * (((i * 104729 + 7) % 97) as f64 / 97.0);
                c
            })
            .collect()
    }
    fn heard(c: &[Cue], from: f64, len: f64) -> (f64, Vec<f32>) {
        let v = (0..(len * HZ) as usize)
            .map(|i| {
                let t = from + i as f64 / HZ;
                let noise = ((i * 31337) % 89) as f32 / 89.0 * 0.45;
                if c.iter().any(|c| t >= c.from && t < c.to) { 1.0 - noise } else { noise }
            })
            .collect();
        (from, v)
    }
    #[test]
    fn retimes() {
        let real = talk(900, 6.0);
        let h = [heard(&real, 300.0, 200.0), heard(&real, 1800.0, 200.0), heard(&real, 3200.0, 200.0)];
        let f = fit(&h, &real).unwrap();
        assert!(f.scale == 1.0 && f.offset.abs() < 0.15, "{f:?}");
        // eleven seconds early
        let early: Vec<Cue> = real.iter().map(|c| Cue { from: c.from - 11.0, to: c.to - 11.0, text: c.text.clone() }).collect();
        let f = fit(&h, &early).unwrap();
        assert!(f.scale == 1.0 && (f.offset - 11.0).abs() < 0.2, "{f:?}");
        // made for a PAL disc
        let k = 25.0 / 23.976;
        let pal: Vec<Cue> = real.iter().map(|c| Cue { from: c.from / k, to: c.to / k, text: c.text.clone() }).collect();
        let f = fit(&h, &pal).unwrap();
        assert!((f.scale - k).abs() < 1e-6 && f.offset.abs() < 0.4, "{f:?}");
        // captions for something else entirely
        let other: Vec<Cue> = talk(700, 9.3).into_iter().rev().map(|c| Cue { from: 4000.0 - c.to, to: 4000.0 - c.from, text: c.text }).collect();
        assert!(fit(&h, &other).is_none());
    }
    #[test]
    fn reads_files() {
        let c = read_srt("\u{feff}1\r\n00:00:01,000 --> 00:00:04,074\r\nHello\r\nthere\r\n\r\n2\r\n00:01:20.5 --> 00:01:25.000 align:start\r\nBye\r\n");
        assert_eq!(c, vec![Cue { from: 1.0, to: 4.074, text: "Hello\nthere".into() }, Cue { from: 80.5, to: 85.0, text: "Bye".into() }]);
        let l = read_lrc("[ar:Someone]\n[00:12.50]One\n[00:15.00][01:15.00]Two", 200.0);
        assert_eq!((l.len(), l[0].to, l[2].text.as_str()), (3, 15.0, "Two"));
        assert!(advert("Subtitles downloaded from Podnapisi.NET") && !advert("I have to sink it. Come on."));
        assert!(noise("[Music]") && noise("Thanks for watching!") && !noise("Thank you."));
    }
    #[test]
    fn prefers_the_same_release() {
        let r = |n: &str, g: &str| serde_json::json!({"subtitleFileName": n, "movieReleaseName": n, "releaseGroup": g, "fpsMilli": 23976});
        let f = "The.Avengers.2012.1080p.BluRay.x264-SPARKS";
        let (a, b, c) = (r("The.Avengers.2012.BluRay.x264-SPARKS", "SPARKS"), r("The.Avengers.2012.DVDRip.X264.AC3-NYDIC", "NYDIC"), r("The.Avengers.2012.BluRay.FORCED", ""));
        assert!(suits(f, 23.976, &a) > suits(f, 23.976, &b) && suits(f, 23.976, &b) > suits(f, 23.976, &c));
    }
}
