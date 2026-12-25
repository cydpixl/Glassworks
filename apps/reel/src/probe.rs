//! Reads any media file with the same engine that plays it: length, size, codec, tags and a picture.
use crate::mpv::{Event, Mpv};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const VIDEO: &[&str] = &[
    "mkv", "mp4", "m4v", "mov", "qt", "webm", "avi", "divx", "wmv", "asf", "flv", "f4v", "mpg", "mpeg", "mpe", "m1v", "m2v", "mpv", "mp2v", "ts", "m2ts", "mts", "m2t", "tp", "trp", "vob", "evo", "ogv", "ogm", "ogx", "3gp",
    "3g2", "3gpp", "rm", "rmvb", "rv", "mxf", "gxf", "dv", "dif", "nut", "nsv", "nuv", "mlv", "mk3d", "wtv", "dvr-ms", "bik", "bk2", "smk", "roq", "ivf", "y4m", "h264", "264", "h265", "265", "hevc", "av1", "obu", "vc1",
    "amv", "mjpeg", "mjpg", "mj2", "xesc", "drc", "yuv", "gifv", "swf", "fli", "flc", "viv", "thp", "pva", "ismv", "cdxl", "xmv", "mve", "film", "cpk", "str", "vro", "tod", "mod", "insv", "360", "braw", "avs",
];
pub const AUDIO: &[&str] = &[
    "mp3", "flac", "m4a", "m4b", "aac", "wav", "wave", "ogg", "oga", "opus", "wma", "aiff", "aif", "aifc", "alac", "ape", "wv", "tta", "tak", "mka", "ac3", "eac3", "ec3", "dts", "dtshd", "thd", "truehd", "mlp", "amr", "awb",
    "ra", "au", "snd", "caf", "mpc", "mp2", "mp1", "spx", "gsm", "voc", "w64", "rf64", "dsf", "dff", "shn", "ofr", "adts", "weba", "ast", "it", "s3m", "xm", "aa3", "oma", "at3", "adx", "qoa", "hca", "brstm", "bcstm", "bfstm",
    "sbc", "aptx", "ac4",
];
pub const SUBS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "idx", "sup", "smi", "ttml", "lrc", "sbv", "stl"];
pub const LISTS: &[&str] = &["m3u", "m3u8", "pls", "cue"];

pub fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
pub fn is_audio(p: &Path) -> bool {
    AUDIO.contains(&ext(p).as_str())
}
/// Extensions that programs also use for things that are not media, so scans leave them alone.
const AMBIGUOUS: &[&str] = &["ts", "mod", "film", "str", "it", "360", "mpv", "sub", "avs", "yuv", "obu", "dif", "film", "aif", "drc", "ast", "xm"];
pub fn is_media(p: &Path) -> bool {
    let e = ext(p);
    VIDEO.contains(&e.as_str()) || AUDIO.contains(&e.as_str())
}
/// For folder scans and download detection.
pub fn looks_like_media(p: &Path) -> bool {
    if !is_media(p) {
        return false;
    }
    if !AMBIGUOUS.contains(&ext(p).as_str()) {
        return true;
    }
    // TypeScript is not a transport stream: check for the 0x47 sync bytes.
    if ext(p) == "ts" {
        use std::io::Read;
        let mut b = [0u8; 377];
        return std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut b)).is_ok() && b[0] == 0x47 && b[188] == 0x47 && b[376] == 0x47;
    }
    false
}

#[derive(Default, Debug, Clone)]
pub struct Probe {
    pub duration: f64,
    pub width: i64,
    pub height: i64,
    pub codec: String,
    pub has_video: bool,
    pub tags: HashMap<String, String>,
    pub thumb: Option<PathBuf>,
}

pub struct Prober(Mpv);
impl Prober {
    pub fn new() -> Result<Self, String> {
        let mut m = Mpv::new(&[
            ("vo", "libmpv"),
            ("ao", "null"),
            ("sid", "no"),
            ("pause", "yes"),
            ("hwdec", "no"),
            ("config", "no"),
            ("load-scripts", "no"),
            ("ytdl", "no"),
            ("terminal", "no"),
            ("idle", "yes"),
            ("keep-open", "yes"),
            ("osd-level", "0"),
            ("vd-lavc-threads", "4"),
            ("vd-lavc-fast", "yes"),
            ("vd-lavc-skiploopfilter", "all"),
            ("demuxer-max-bytes", "24MiB"),
            ("demuxer-readahead-secs", "1"),
            ("audio-display", "embedded-first"),
            ("access-references", "no"),
        ])?;
        m.init_sw()?;
        Ok(Prober(m))
    }
    fn wait(&self, want: Event, secs: f32) -> bool {
        let end = Instant::now() + Duration::from_secs_f32(secs);
        while Instant::now() < end {
            match self.0.poll(0.05) {
                e if e == want => return true,
                Event::Failed(_) => return false,
                _ => {}
            }
        }
        false
    }
    pub fn load(&self, path: &Path) -> bool {
        while self.0.poll(0.0) != Event::None {}
        self.0.cmd(&["loadfile", &path.to_string_lossy()]).is_ok() && self.wait(Event::Loaded, 12.0)
    }
    /// A picture at `t` seconds that fits in a `max` box.
    pub fn frame(&self, t: Option<f64>, max: usize, wait: f32) -> Option<(usize, usize, Vec<u8>)> {
        if let Some(t) = t {
            while self.0.poll(0.0) != Event::None {}
            self.0.cmd(&["seek", &format!("{t:.2}"), "absolute+keyframes"]).ok()?;
            self.wait(Event::Restart, wait);
        }
        let end = Instant::now() + Duration::from_secs_f32(wait);
        while !self.0.frame_ready() {
            if Instant::now() > end {
                return None;
            }
            self.0.poll(0.01);
        }
        let (w, h) = (self.0.num("dwidth")?, self.0.num("dheight")?);
        if w < 2.0 || h < 2.0 {
            return None;
        }
        let k = (max as f64 / w.max(h)).min(1.0);
        let (w, h) = (((w * k) as usize).max(2) & !1, ((h * k) as usize).max(2) & !1);
        Some((w, h, self.0.render_sw(w, h)?))
    }
    pub fn probe(&self, path: &Path) -> Option<Probe> {
        if !self.load(path) {
            return None;
        }
        let mut p = Probe { duration: self.0.num("duration").unwrap_or(0.0), ..Default::default() };
        if let Some(m) = self.0.json("metadata").as_object() {
            p.tags = m.iter().map(|(k, v)| (k.to_lowercase(), v.as_str().unwrap_or_default().to_string())).collect();
        }
        let mut cover = false;
        for t in self.0.json("track-list").as_array().into_iter().flatten() {
            if t["type"] == "video" {
                if t["albumart"] == true || t["image"] == true {
                    cover = true;
                } else if !p.has_video {
                    p.has_video = true;
                    p.width = t["demux-w"].as_i64().unwrap_or(0);
                    p.height = t["demux-h"].as_i64().unwrap_or(0);
                    p.codec = t["codec"].as_str().unwrap_or_default().to_string();
                }
            } else if t["type"] == "audio" && p.codec.is_empty() {
                p.codec = t["codec"].as_str().unwrap_or_default().to_string();
            }
        }
        if p.has_video || cover {
            let at = (p.has_video && p.duration > 4.0).then_some(p.duration * 0.14);
            let mut shot = self.frame(at, 640, 6.0);
            // black opening? look further in
            if let (Some((_, _, px)), true) = (&shot, p.has_video && p.duration > 30.0)
                && brightness(px) < 0.05
            {
                shot = self.frame(Some(p.duration * 0.33), 640, 6.0).or(shot);
            }
            if let Some((w, h, px)) = shot {
                let out = art_path(&path.to_string_lossy(), "t");
                let rgb: Vec<u8> = px.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
                if let Some(img) = image::RgbImage::from_raw(w as u32, h as u32, rgb)
                    && img.save(&out).is_ok()
                {
                    p.thumb = Some(out);
                }
            }
        }
        let _ = self.0.cmd(&["stop"]);
        Some(p)
    }
}
fn brightness(px: &[u8]) -> f32 {
    let n = px.len() / 4;
    px.chunks_exact(4).step_by(17).map(|c| c[1] as f32 / 255.0).sum::<f32>() / (n as f32 / 17.0).max(1.0)
}
pub fn art_path(key: &str, tag: &str) -> PathBuf {
    // FNV-1a: stable between runs, unlike the standard hasher
    let h = key.to_lowercase().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    crate::db::data_dir().join("art").join(format!("{h:016x}{tag}.jpg"))
}
