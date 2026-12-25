//! What happens to a snip after it is taken: improving, reading the words, hiding secrets, saving.
use crate::gfx::{P, R};
use crate::shot::{self, Img};
use crate::store::{self, Snip};
use std::sync::Arc;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

#[derive(Clone, Debug)]
pub struct Word {
    pub s: String,
    pub r: R,
}
/// A finished snip. Places are in `raw` pixels.
pub struct Ready {
    pub snip: Snip,
    pub raw: Arc<Img>,
    /// the improved picture, or the same one when Improve is off
    pub base: Arc<Img>,
    /// what gets copied and saved: `base` with secrets covered
    pub out: Arc<Img>,
    pub hides: Vec<R>,
}
impl Ready {
    /// How many `base` pixels one `raw` pixel became.
    pub fn k(&self) -> f32 {
        self.base.w as f32 / self.raw.w as f32
    }
}

pub fn threads_ready() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}
/// Reads the picture with Windows' own text recognition, on this PC. Lines of words.
pub fn read(img: &Img) -> Vec<Vec<Word>> {
    let go = || -> windows::core::Result<Vec<Vec<Word>>> {
        let e = OcrEngine::TryCreateFromUserProfileLanguages()?;
        let max = OcrEngine::MaxImageDimension()? as f32;
        let k = (max / img.w.max(img.h) as f32).min(1.0);
        let small = (k < 1.0).then(|| img.resize((img.w as f32 * k) as usize, (img.h as f32 * k) as usize));
        let i = small.as_ref().unwrap_or(img);
        let w = DataWriter::new()?;
        w.WriteBytes(&i.px)?;
        let b = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Bgra8, i.w as i32, i.h as i32)?;
        let mut out = vec![];
        for l in e.RecognizeAsync(&b)?.join()?.Lines()? {
            let mut v = vec![];
            for x in l.Words()? {
                let a = x.BoundingRect()?;
                v.push(Word { s: x.Text()?.to_string(), r: crate::gfx::r(a.X / k, a.Y / k, a.Width / k, a.Height / k) });
            }
            out.push(v);
        }
        Ok(out)
    };
    go().unwrap_or_default()
}
pub fn text(lines: &[Vec<Word>]) -> String {
    lines.iter().map(|l| l.iter().map(|w| w.s.as_str()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n")
}

const KEYS: [&str; 22] = [
    "sk-", "sk_", "pk_live", "rk_live", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "glpat-", "xoxb-", "xoxp-", "xapp-", "akia", "asia", "aiza", "eyj", "hf_", "vcp_", "npm_", "sbp_", "ya29.",
];
fn looks_like_key(s: &str) -> bool {
    let s = s.trim_matches(|c: char| !c.is_alphanumeric());
    let low = s.to_lowercase();
    if s.len() >= 14 && KEYS.iter().any(|k| low.starts_with(k)) && s.chars().any(|c| c.is_ascii_digit()) {
        return true;
    }
    // long, and a jumble of capitals, small letters and digits: not a path, a link or a name
    let n = |f: fn(&char) -> bool| s.chars().filter(f).count();
    s.len() >= 28
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_+=.".contains(c))
        && n(char::is_ascii_uppercase) >= 4
        && n(char::is_ascii_lowercase) >= 4
        && n(char::is_ascii_digit) >= 4
}
fn luhn(d: &[u32]) -> bool {
    (13..=19).contains(&d.len()) && d.iter().rev().enumerate().map(|(i, x)| if i % 2 == 0 { *x } else if x * 2 > 9 { x * 2 - 9 } else { x * 2 }).sum::<u32>() % 10 == 0
}
/// Places that show a key, a password after its label, a card number or, if asked, an email address.
pub fn secrets(lines: &[Vec<Word>], keys: bool, emails: bool) -> Vec<R> {
    let mut out = vec![];
    for l in lines {
        let mut hit = vec![false; l.len()];
        for (i, w) in l.iter().enumerate() {
            let low = w.s.to_lowercase();
            if keys {
                // a key's opening, with the rest read as the next word
                let split = KEYS.iter().any(|k| k.contains(['-', '_']) && low.starts_with(k)) && l.get(i + 1).is_some_and(|x| x.s.len() >= 8 && x.s.chars().any(|c| c.is_ascii_digit()));
                if split || looks_like_key(&w.s) {
                    hit[i] = true;
                    // reading can break one long key into pieces: take what follows it too
                    for (j, x) in l.iter().enumerate().skip(i + 1) {
                        if x.s.len() < 6 || !x.s.chars().any(|c| c.is_ascii_digit()) {
                            break;
                        }
                        hit[j] = true;
                    }
                }
                // KEY=value written as one word
                if let Some((name, v)) = w.s.split_once(['=', ':'])
                    && v.len() >= 6
                    && !v.starts_with("//")
                    && label(&name.to_lowercase())
                {
                    hit[i] = true;
                }
                let bare = low.trim_end_matches([':', '=']);
                if i + 1 < l.len() && label(bare) {
                    let next = &l[i + 1].s;
                    let (sep, v) = if next == ":" || next == "=" { (true, i + 2) } else { (bare.len() < low.len(), i + 1) };
                    if sep && l.get(v).is_some_and(|x| x.s.chars().count() >= 6) {
                        hit[v] = true;
                    }
                }
                // digits in a row, however they were spaced
                let mut d: Vec<u32> = vec![];
                for j in i..l.len() {
                    let s = l[j].s.replace('-', "");
                    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) || d.len() + s.len() > 19 {
                        break;
                    }
                    d.extend(s.chars().filter_map(|c| c.to_digit(10)));
                    if luhn(&d) && (d.len() == 15 || d.len() == 16) {
                        hit[i..=j].fill(true);
                    }
                }
            }
            if emails && let Some((a, b)) = low.split_once('@') && !a.is_empty() && b.contains('.') {
                hit[i] = true;
            }
        }
        out.extend(l.iter().zip(&hit).filter(|(_, h)| **h).map(|(w, _)| w.r.grow(w.r.h() * 0.22 + 1.0)));
    }
    out
}
fn label(s: &str) -> bool {
    let s = s.replace(['_', '-', ' '], "");
    ["password", "passwd", "passcode", "apikey", "secret", "secretkey", "accesstoken", "token", "authtoken", "clientsecret", "privatekey"].iter().any(|k| s.ends_with(k))
}

pub struct Taken {
    pub id: u64,
    pub img: Img,
    pub lasso: Option<Vec<P>>,
    pub title: String,
    pub app: String,
}
/// Runs away from the windows, so nothing on screen waits for it.
pub fn work(mut t: Taken) -> Result<Ready, String> {
    if let Some(p) = &t.lasso {
        t.img.lasso(p);
    }
    let c = store::cfg();
    let raw = Arc::new(t.img);
    let base = if c.improve { Arc::new(shot::improve(&raw)) } else { raw.clone() };
    let k = base.w as f32 / raw.w as f32;
    let lines = read(&base);
    let hides: Vec<R> = secrets(&lines, c.hide_keys, c.hide_emails).iter().map(|a| a.scale(1.0 / k)).collect();
    let out = if hides.is_empty() {
        base.clone()
    } else {
        let mut o = (*base).clone();
        hides.iter().for_each(|a| shot::hide(&mut o, a.scale(k)));
        Arc::new(o)
    };
    // the words kept for searching must not hold what the picture hides
    let kept: Vec<Vec<Word>> = lines.iter().map(|l| l.iter().filter(|w| !hides.iter().any(|h| h.scale(k).has(w.r.c()))).cloned().collect()).collect();
    let mut snip = Snip { id: t.id, title: t.title, app: t.app, when: crate::sys::now(), text: text(&kept).chars().take(20000).collect(), ..Default::default() };
    store::keep(&mut snip, &out)?;
    Ok(Ready { snip, raw, base, out, hides })
}
/// A snip from the library, as it was saved.
pub fn reopen(s: &Snip) -> Option<Ready> {
    let img = Arc::new(Img::load(std::path::Path::new(&s.file))?);
    Some(Ready { snip: s.clone(), raw: img.clone(), base: img.clone(), out: img, hides: vec![] })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line(s: &str) -> Vec<Vec<Word>> {
        vec![s.split(' ').enumerate().map(|(i, w)| Word { s: w.into(), r: crate::gfx::r(i as f32 * 100.0, 0.0, 90.0, 10.0) }).collect()]
    }
    fn hits(s: &str) -> usize {
        secrets(&line(s), true, false).len()
    }
    #[test]
    fn finds_secrets() {
        assert_eq!(hits("key sk-ant-api03-Zx81kPq0aLm29 ok"), 1);
        assert_eq!(hits("key sk-proj-Zx81 kPqOaLm29TbQw7 ok"), 2);
        assert_eq!(hits("Password: hunter22"), 1);
        assert_eq!(hits("API_KEY=abc123def"), 1);
        assert_eq!(hits("card 4242 4242 4242 4242 end"), 4);
        assert_eq!(hits("aB3dE5fG7hJ9kL1mN3pQ5rS7tU9v"), 1);
    }
    #[test]
    fn leaves_the_rest() {
        assert_eq!(hits("Forgot your password? Click here"), 0);
        assert_eq!(hits("C:\\Users\\someone\\Documents\\Project2026\\ReadMe1.md"), 0);
        assert_eq!(hits("commit 48a229cea1b2c3d4e5f60718293a4b5c6d7e8f90"), 0);
        assert_eq!(hits("Tokens used: 125000 of 200000"), 0);
        assert_eq!(hits("me@example.com"), 0);
        assert_eq!(secrets(&line("me@example.com"), false, true).len(), 1);
    }
}
