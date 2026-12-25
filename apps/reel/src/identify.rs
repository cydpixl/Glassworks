//! Works out what a file is: from where it was downloaded, its name, its tags, and (if allowed) an online lookup.
use crate::db::{Db, Item, Settings, now, unix};
use crate::probe::{Prober, art_path, is_audio};
use base64::Engine as _;
use regex_lite::{Captures, Regex};
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

macro_rules! re {
    ($s:expr) => {{
        static R: OnceLock<Regex> = OnceLock::new();
        R.get_or_init(|| Regex::new($s).unwrap())
    }};
}
fn num(c: &Captures, i: usize) -> i64 {
    c.get(i).and_then(|m| m.as_str().parse().ok()).unwrap_or(0)
}

/// Windows notes the address a browser download came from in a hidden stream beside the file.
pub fn origin(path: &Path) -> String {
    let mut s = path.as_os_str().to_owned();
    s.push(":Zone.Identifier");
    let raw = std::fs::read(s).unwrap_or_default();
    let t = String::from_utf8_lossy(&raw);
    t.lines().filter_map(|l| l.strip_prefix("HostUrl=").or(l.strip_prefix("ReferrerUrl="))).collect::<Vec<_>>().join(" ")
}
/// Downloader sites wrap the real address in their own link, often as base64. Unwrap it.
fn unwrap_urls(s: &str) -> String {
    let mut all = percent(s);
    for m in re!(r"[A-Za-z0-9_\-+/]{40,}").find_iter(s) {
        for e in [&base64::engine::general_purpose::URL_SAFE_NO_PAD, &base64::engine::general_purpose::STANDARD_NO_PAD] {
            if let Ok(b) = e.decode(m.as_str())
                && let Ok(t) = String::from_utf8(b)
                && t.contains("http")
            {
                all.push(' ');
                all.push_str(&percent(&t));
                break;
            }
        }
    }
    all
}
fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            o.push(v);
            i += 3;
        } else {
            o.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&o).into_owned()
}
pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn sane(t: i64) -> i64 {
    if (unix(2006, 1, 1)..=now() + 86400).contains(&t) { t } else { 0 }
}
/// Post ids carry the time they were made.
fn x_time(id: i64) -> i64 {
    if id < 1 << 40 { 0 } else { sane(((id >> 22) + 1288834974657) / 1000) }
}
fn tiktok_time(id: i64) -> i64 {
    sane(id >> 32)
}

/// Turns "Some.Movie.2009.1080p.BluRay" into its title, year, and whether it wore release tags.
pub fn clean(name: &str) -> (String, i64, bool) {
    let mut s = re!(r"\[[^\]]*\]|\{[^}]*\}").replace_all(name, " ").into_owned();
    if !s.contains(' ') || s.matches('.').count() > 3 {
        s = s.replace('.', " ");
    }
    s = s.replace('_', " ");
    let tags = re!(
        r"(?i)\b(2160p|1440p|1080p|1080i|720p|576p|480p|4k|uhd|blu-?ray|b[dr]-?rip|web-?rip|web-?dl|hd-?rip|dvd-?rip|dvdscr|hdtv|hdcam|telesync|remux|x26[45]|h ?\.?26[45]|hevc|xvid|divx|10bit|hdr10?|dts|ac3|aac\d?|ddp?5|yify|yts|rarbg|proper|repack|extended cut|directors cut|imax)\b"
    );
    let first_tag = tags.find(&s).map(|m| m.start());
    let mut year = 0;
    let mut cut = first_tag.unwrap_or(s.len());
    // the last plausible year before the tags wins, so "2012 (2009)" and "Blade Runner 2049 (2017)" work
    let years: Vec<(usize, i64)> = re!(r"\b(19[2-9]\d|20[0-4]\d)\b").captures_iter(&s).filter_map(|c| c.get(1).map(|m| (m.start(), num(&c, 1)))).filter(|y| y.0 < cut).collect();
    if let Some(&(at, y)) = years.last()
        && s[..at].chars().any(|c| c.is_alphanumeric())
    {
        year = y;
        cut = at;
    }
    let t = s[..cut].trim_matches(|c: char| !c.is_alphanumeric() && !"!?.')".contains(c)).trim();
    let t = t.trim_end_matches(['(', '-', ' ']).to_string();
    (re!(r"\s+").replace_all(&t, " ").into_owned(), year, first_tag.is_some())
}

fn norm(s: &str) -> String {
    let s: String = s.to_lowercase().replace('&', " and ").chars().filter(|c| *c != '\'' && *c != '’').map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let w: Vec<&str> = s.split_whitespace().filter(|w| !matches!(*w, "the" | "a" | "an")).collect();
    w.join(" ")
}
/// Share of the words the two have in common.
pub fn alike(a: &str, b: &str) -> f32 {
    let (a, b) = (norm(a), norm(b));
    let (a, b): (Vec<_>, Vec<_>) = (a.split(' ').collect(), b.split(' ').collect());
    let hit = a.iter().filter(|w| b.contains(w)).count();
    2.0 * hit as f32 / (a.len() + b.len()).max(1) as f32
}

/// Everything that can be told without going online.
pub fn offline(path: &Path, origin: &str, tags: &std::collections::HashMap<String, String>, duration: f64, video: bool) -> Item {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let tag = |k: &str| tags.get(k).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let mut it = Item { path: path.to_string_lossy().into_owned(), title: stem.clone(), kind: "video".into(), duration, ..Default::default() };
    let note = [tag("purl"), tag("comment"), tag("url"), tag("synopsis")].into_iter().flatten().collect::<Vec<_>>().join(" ");
    let from = unwrap_urls(&format!("{origin} {note}"));
    let low = from.to_lowercase();
    let lname = stem.to_lowercase();
    it.source_url = re!(r#"https?://[^\s"']+"#).find(&unwrap_urls(&note)).or(re!(r#"https?://[^\s"']+"#).find(origin)).map(|m| m.as_str().to_string()).unwrap_or_default();

    // Sound only (a cover picture does not count): a song.
    if is_audio(path) || !video {
        it.kind = "song".into();
        let (mut artist, mut title) = (tag("artist").or(tag("album_artist")).unwrap_or_default(), tag("title").unwrap_or_default());
        if title.is_empty() {
            let s = re!(r"(?i)\s*[\(\[](official|lyric|audio|visuali[sz]er|hq|hd|4k|explicit|music video)[^\)\]]*[\)\]]").replace_all(&stem, "").replace('_', " ");
            let s = re!(r"^\d{1,3}\s*[-.)]\s+").replace(&s, "").into_owned();
            match s.split_once(" - ") {
                Some((a, t)) if artist.is_empty() => (artist, title) = (a.trim().into(), t.trim().into()),
                Some((_, t)) => title = t.trim().into(),
                None => title = s.trim().into(),
            }
        }
        (it.title, it.artist) = (title, artist);
        it.album = tag("album").unwrap_or_default();
        it.year = tag("date").or(tag("year")).and_then(|d| d.get(..4)?.parse().ok()).unwrap_or(0);
        it.genres = tag("genre").unwrap_or_default();
        return it;
    }

    // An episode?
    let ep = re!(r"(?i)^(.*?)[\s._\-\[(]*\bs(\d{1,2})[\s._]*e(\d{1,3})(?:\b|e|-)(.*)$")
        .captures(&stem)
        .or_else(|| re!(r"(?i)^(.*?)[\s._\-]+(\d{1,2})x(\d{2,3})\b(.*)$").captures(&stem))
        .or_else(|| re!(r"(?i)^(.*?)[\s._\-]*season[\s._]*(\d{1,2})[\s._\-,]*episode[\s._]*(\d{1,3})(.*)$").captures(&stem));
    if let Some(c) = ep {
        let mut show = clean(&c[1]);
        if show.0.is_empty() {
            // "Show/Season 1/S01E01.mkv"
            let up = path.ancestors().skip(1).filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).find(|n| !re!(r"(?i)^(season|series|s)\s*\d+").is_match(n));
            show = clean(&up.unwrap_or_default());
        }
        it.kind = "episode".into();
        (it.show, it.year) = (show.0, show.1);
        (it.season, it.episode) = (num(&c, 2), num(&c, 3));
        let rest = clean(&format!("x {}", &c[4])).0;
        it.title = rest.trim_start_matches('x').trim_matches([' ', '-']).to_string();
        return it;
    }

    // A clip from a social app? The address says so, or the name does.
    let has = |ws: &[&str]| ws.iter().any(|w| low.contains(w));
    let named = |ws: &[&str]| ws.iter().any(|w| lname.contains(w));
    let long_id = re!(r"(?:^|\D)(\d{18,19})(?:\D|$)").captures(&stem).map(|c| num(&c, 1)).unwrap_or(0);
    let platform = if has(&["twimg.com", "//x.com", "//twitter.com", "www.x.com", "mobile.twitter", "dl.tvdl.app"]) || named(&["ssstwitter", "twitsave", "tvdl-x-", "twittervid", "savetwitter", "xdownloader"]) {
        "X"
    } else if has(&["tiktok", "ssstik", "snaptik", "tikwm", "tikcdn", "musicaldown", "muscdn"]) || named(&["tiktok", "ssstik", "snaptik", "tikwm", "musicaldown"]) || re!(r"^vid:v\d").is_match(note.trim()) {
        "TikTok"
    } else if has(&["instagram", "snapinsta", "saveinsta", "igram."]) || named(&["snapinsta", "saveinsta", "instagram", "igram"]) {
        "Instagram"
    } else if has(&["youtube.com", "youtu.be", "googlevideo"]) || named(&["ytdown", "y2mate", "ytshorts"]) || re!(r"\[[A-Za-z0-9_-]{11}\]$").is_match(&stem) {
        "YouTube"
    } else if has(&["redd.it", "reddit.com"]) || named(&["rdt_", "redditsave", "rapidsave"]) {
        "Reddit"
    } else if has(&["twitch.tv", "ttvnw"]) {
        "Twitch"
    } else if has(&["fbcdn", "facebook.com", "fb.watch"]) {
        "Facebook"
    } else if has(&["snapchat", "sc-cdn"]) {
        "Snapchat"
    } else if has(&["discordapp", "discord.com"]) {
        "Discord"
    } else if has(&["kick.com"]) {
        "Kick"
    } else if has(&["vimeo"]) {
        "Vimeo"
    } else if long_id >> 60 == 6 || (long_id >> 32) > unix(2017, 1, 1) && (long_id >> 32) < now() + 86400 {
        "TikTok"
    } else if re!(r"^[A-Za-z0-9_]{1,15}[-_ ]\d{18,19}").is_match(&stem) && x_time(long_id) > 0 {
        "X"
    } else {
        ""
    };
    if !platform.is_empty() {
        it.kind = "clip".into();
        it.platform = platform.into();
        let in_url = |r: &Regex| r.captures(&from).map(|c| num(&c, 1)).unwrap_or(0);
        match platform {
            "X" => {
                let id = [long_id, in_url(re!(r"status/(\d{15,20})")), in_url(re!(r"(?:amplify_video|ext_tw_video|tweet_video)/(\d{15,20})"))].into_iter().find(|i| *i > 0).unwrap_or(0);
                it.made_at = x_time(id);
                it.handle = re!(r"(?:x|twitter)\.com/([A-Za-z0-9_]{1,15})/status")
                    .captures(&from)
                    .or_else(|| re!(r"^tvdl-x-([A-Za-z0-9_]{1,15})-\d+p").captures(&stem))
                    .or_else(|| re!(r"^@?([A-Za-z0-9_]{1,15})[-_ ]\d{18,19}").captures(&stem))
                    .map(|c| c[1].to_string())
                    .filter(|h| h != "i")
                    .unwrap_or_default();
            }
            "TikTok" => {
                let id = [long_id, in_url(re!(r"video/(\d{18,19})")), in_url(re!(r"item_id=(\d{18,19})"))].into_iter().find(|i| *i > 0).unwrap_or(0);
                it.made_at = tiktok_time(id);
                if it.made_at == 0 {
                    it.made_at = re!(r"_(1[5-9]\d{8})\d{3}(?:\D|$)").captures(&stem).map(|c| sane(num(&c, 1))).unwrap_or(0);
                }
                it.handle = re!(r"@([A-Za-z0-9_.]{2,24})").captures(&stem).or_else(|| re!(r"tiktok\.com/@([A-Za-z0-9_.]{2,24})").captures(&from)).map(|c| re!(r"_\d{10,}$").replace(c[1].trim_end_matches('.'), "").into_owned()).unwrap_or_default();
            }
            "Discord" => it.made_at = re!(r"attachments/\d+/(\d{17,20})").captures(&from).map(|c| sane(((num(&c, 1) >> 22) + 1420070400000) / 1000)).unwrap_or(0),
            _ => {}
        }
        if it.made_at == 0 {
            it.made_at = tag("date").or(tag("creation_time")).and_then(|d| day(&d)).unwrap_or(0);
        }
        if it.handle.is_empty() {
            it.handle = tag("uploader").or(tag("artist")).map(|s| s.trim_start_matches('@').to_string()).unwrap_or_default();
        }
        let named = tag("title").or(tag("description")).filter(|t| t.len() > 2);
        // a name made only of ids and site names is not a title
        let bare = re!(r"(?i)ssstik|snaptik|tikwm|ssstwitter|twitsave|savetwitter|tvdl|snapinsta|saveinsta|y2mate|musicaldown|tiktok|download|video|\d{6,}|\d{3,4}p|\[[A-Za-z0-9_-]{11}\]|io").replace_all(&stem, "").into_owned();
        let bare_words = bare.replace(['_', '.', '@', '-', '(', ')'], " ").replace(&it.handle, " ");
        it.title = named.unwrap_or_else(|| if bare_words.split_whitespace().map(|w| w.len()).sum::<usize>() > 7 { re!(r"\s*\[[A-Za-z0-9_-]{11}\]$").replace(&stem, "").into_owned() } else { clip_title(&it) });
        it.title = it.title.lines().next().unwrap_or_default().chars().take(140).collect();
        return it;
    }

    // Game and screen recordings carry their own date.
    if let Some(c) = re!(r"^(.*?)[\s_-]*(20\d\d)[.\-_](\d\d)[.\-_](\d\d)[\sT_-]+(\d\d)[.\-_](\d\d)[.\-_](\d\d)").captures(&stem) {
        it.kind = "clip".into();
        it.platform = "Capture".into();
        it.made_at = unix(num(&c, 2), num(&c, 3), num(&c, 4)) + num(&c, 5) * 3600 + num(&c, 6) * 60 + num(&c, 7);
        let g = c[1].trim().to_string();
        it.title = if g.is_empty() { "Screen recording".into() } else { g };
        return it;
    }

    // A film: release tags or a year in the name, and long enough.
    let (t, y, tagged) = clean(&stem);
    if (tagged || y > 0) && duration > 45.0 * 60.0 && !t.is_empty() || (duration > 70.0 * 60.0 && !t.is_empty()) {
        it.kind = "movie".into();
        (it.title, it.year) = (t, y);
        return it;
    }
    if let Some(t) = tag("title").filter(|t| t.len() > 2) {
        it.title = t;
    }
    it.made_at = tag("creation_time").and_then(|d| day(&d)).unwrap_or(0);
    it
}
fn clip_title(it: &Item) -> String {
    let mut s = format!("{} clip", it.platform);
    if !it.handle.is_empty() {
        s += &format!(" by @{}", it.handle);
    }
    s
}
/// Earlier versions put the date in the name; it belongs on the line below.
pub fn undated(title: &str) -> String {
    let t = re!(r"^((?:X|TikTok|Instagram|YouTube|Reddit|Twitch|Facebook|Snapchat|Discord|Kick|Vimeo) clip(?: by @\S+)?|Recording), \d{1,2} [A-Z][a-z]{2} \d{4}$").replace(title, "$1");
    if t == "Recording" { "Screen recording".into() } else { t.into_owned() }
}
fn day(d: &str) -> Option<i64> {
    let c = re!(r"^(\d{4})-?(\d\d)-?(\d\d)").captures(d)?;
    Some(sane(unix(num(&c, 1), num(&c, 2), num(&c, 3)))).filter(|t| *t > 0)
}

// ---------------------------------------------------------------- online

pub fn http() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(12))).user_agent("media-player/1.0").build().into())
}
pub fn get_json(url: &str) -> Option<Value> {
    json(url)
}
fn json(url: &str) -> Option<Value> {
    http().get(url).call().ok()?.body_mut().read_json().ok()
}
fn picture(url: &str, key: &str, tag: &str) -> String {
    if !url.starts_with("https://") {
        return String::new();
    }
    let out = art_path(key, tag);
    if out.exists() {
        return out.to_string_lossy().into_owned();
    }
    let get = || -> Option<PathBuf> {
        let mut b = vec![];
        http().get(url).call().ok()?.body_mut().as_reader().take(12 << 20).read_to_end(&mut b).ok()?;
        let img = image::load_from_memory(&b).ok()?;
        let img = if img.width() > 1920 { img.resize(1920, 1920, image::imageops::FilterType::Triangle) } else { img };
        img.into_rgb8().save(&out).ok()?;
        Some(out.clone())
    };
    get().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}
fn strip_html(s: &str) -> String {
    re!(r"<[^>]*>").replace_all(s, "").replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").trim().to_string()
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// Fills in what the internet knows. Only a cleaned-up title is ever sent, never the file or its path.
pub fn online(it: &mut Item) -> bool {
    match it.kind.as_str() {
        "movie" => film(it),
        "episode" => episode(it),
        "song" => song(it),
        "clip" => clip(it),
        _ => false,
    }
}
/// The number films and shows are filed under everywhere; captions are looked up by it.
pub fn imdb(it: &Item) -> Option<String> {
    let id = if it.kind == "episode" { text(&show(it)?["externals"]["imdb"]) } else { text(&film_match(it)?["imdb_id"]) };
    re!(r"^tt\d+$").is_match(&id).then_some(id)
}
fn show(it: &Item) -> Option<Value> {
    let v = json(&format!("https://api.tvmaze.com/search/shows?q={}", encode(&it.show)))?;
    v.as_array()?.iter().map(|r| &r["show"]).find(|s| alike(&it.show, s["name"].as_str().unwrap_or_default()) > 0.8 && (it.year == 0 || text(&s["premiered"]).starts_with(&it.year.to_string()))).cloned()
}
fn film_year(m: &Value) -> i64 {
    text(&m["releaseInfo"]).get(..4).and_then(|y| y.parse().ok()).unwrap_or(0)
}
fn film_match(it: &Item) -> Option<Value> {
    let v = json(&format!("https://v3-cinemeta.strem.io/catalog/movie/top/search={}.json", encode(&it.title)))?;
    let list = v["metas"].as_array()?;
    let year = film_year;
    // Results come most popular first, so the first that passes a test wins. Strictest test first.
    let near = |m: &Value| it.year > 0 && (year(m) - it.year).abs() <= 1;
    let name = |m: &Value| text(&m["name"]);
    let starts = |m: &Value| {
        let (a, b) = (norm(&it.title) + " ", norm(&name(m)) + " ");
        b.len() > 2 && a.starts_with(&b)
    };
    let pick = |f: &dyn Fn(&Value) -> bool| list.iter().find(|m| f(m));
    pick(&|m| near(m) && alike(&it.title, &name(m)) > 0.95)
        .or_else(|| pick(&|m| near(m) && alike(&it.title, &name(m)) > 0.7))
        .or_else(|| pick(&|m| near(m) && starts(m))) // "Dune Part One" is filed as "Dune"
        .or_else(|| pick(&|m| alike(&it.title, &name(m)) > 0.95)) // the year in the name was wrong
        .cloned()
}
fn film(it: &mut Item) -> bool {
    let Some(m) = film_match(it) else { return false };
    let id = text(&m["imdb_id"]);
    if !re!(r"^tt\d+$").is_match(&id) {
        return false;
    }
    it.title = text(&m["name"]);
    it.year = film_year(&m);
    it.poster = picture(&format!("https://images.metahub.space/poster/medium/{id}/img"), &id, "p");
    it.backdrop = picture(&format!("https://images.metahub.space/background/medium/{id}/img"), &id, "b");
    if let Some(d) = json(&format!("https://v3-cinemeta.strem.io/meta/movie/{id}.json")) {
        it.overview = text(&d["meta"]["description"]);
        it.genres = d["meta"]["genres"].as_array().or(d["meta"]["genre"].as_array()).map(|g| g.iter().map(text).take(3).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    }
    true
}
fn episode(it: &mut Item) -> bool {
    let Some(s) = show(it) else { return false };
    let Some(id) = s["id"].as_i64() else { return false };
    let key = format!("tvmaze{id}");
    it.show = text(&s["name"]);
    it.year = text(&s["premiered"]).get(..4).and_then(|y| y.parse().ok()).unwrap_or(0);
    it.genres = s["genres"].as_array().map(|g| g.iter().map(text).take(3).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    it.overview = strip_html(&text(&s["summary"]));
    // the show's own poster and wide picture, not a frame from one episode
    let tt = text(&s["externals"]["imdb"]);
    if re!(r"^tt\d+$").is_match(&tt) {
        it.poster = picture(&format!("https://images.metahub.space/poster/medium/{tt}/img"), &tt, "p");
        it.backdrop = picture(&format!("https://images.metahub.space/background/medium/{tt}/img"), &tt, "b");
    } else {
        (it.poster, it.backdrop) = Default::default();
    }
    if it.poster.is_empty() {
        it.poster = picture(&text(&s["image"]["original"]), &key, "p");
    }
    if it.backdrop.is_empty() {
        let all = json(&format!("https://api.tvmaze.com/shows/{id}/images"));
        let wide = all.as_ref().and_then(|v| v.as_array()?.iter().find(|i| i["type"] == "background").map(|i| text(&i["resolutions"]["original"]["url"])));
        it.backdrop = picture(&wide.unwrap_or_default(), &key, "b");
    }
    if let Some(e) = json(&format!("https://api.tvmaze.com/shows/{id}/episodebynumber?season={}&number={}", it.season, it.episode)) {
        if e["name"].is_string() {
            it.title = text(&e["name"]);
        }
        let o = strip_html(&text(&e["summary"]));
        if !o.is_empty() {
            it.overview = o;
        }
        let still = picture(&text(&e["image"]["original"]), &format!("{key}s{}e{}", it.season, it.episode), "b");
        if !still.is_empty() {
            it.thumb = still;
        }
    }
    true
}
fn song(it: &mut Item) -> bool {
    if song_named(it) {
        return true;
    }
    // uploads are often tagged with the uploader, and carry "Artist - Title [ALBUM] 2011" as their name
    let bare = re!(r"\s*[\[(][^\])]*[\])]|\s+(19|20)\d\d$").replace_all(&it.title, "").into_owned();
    let bare = re!(r"\s+(19|20)\d\d$").replace(&bare, "").into_owned();
    let Some((a, t)) = bare.split_once(" - ") else { return false };
    let mut j = Item { artist: a.trim().into(), title: t.trim().into(), ..it.clone() };
    let ok = song_named(&mut j);
    if ok {
        *it = j;
    }
    ok
}
fn song_named(it: &mut Item) -> bool {
    // "01" or "Track 3" would match nonsense
    if it.title.chars().filter(|c| c.is_alphabetic()).count() < 3 || it.artist.is_empty() {
        return false;
    }
    let bare = re!(r"(?i)\s*[\(\[]?\b(feat|ft|featuring)\b.*$").replace(&it.title, "").into_owned();
    let Some(v) = json(&format!("https://itunes.apple.com/search?entity=song&limit=8&term={}", encode(&format!("{} {}", it.artist, bare)))) else { return false };
    let first = |s: &str| re!(r"(?i)\s*(,|&| x |feat|ft\.).*$").replace(s, "").into_owned();
    let hit = v["results"].as_array().into_iter().flatten().find(|r| {
        let name = re!(r"(?i)\s*[\(\[](feat|ft|with)\b.*$").replace(r["trackName"].as_str().unwrap_or_default(), "").into_owned();
        let len = r["trackTimeMillis"].as_f64().unwrap_or(0.0) / 1000.0;
        alike(&bare, &name) > 0.8 && alike(&first(&it.artist), &first(r["artistName"].as_str().unwrap_or_default())) > 0.6 && (it.duration < 1.0 || (len - it.duration).abs() < 25.0)
    });
    let Some(r) = hit else { return false };
    it.title = text(&r["trackName"]);
    it.artist = text(&r["artistName"]);
    it.album = text(&r["collectionName"]);
    it.year = text(&r["releaseDate"]).get(..4).and_then(|y| y.parse().ok()).unwrap_or(it.year);
    it.genres = text(&r["primaryGenreName"]);
    it.poster = picture(&text(&r["artworkUrl100"]).replace("100x100bb", "600x600bb"), &format!("itunes{}", r["collectionId"]), "p");
    true
}
fn clip(it: &mut Item) -> bool {
    let ask = |u: String| json(&u).filter(|v| v["error"].is_null());
    match it.platform.as_str() {
        "TikTok" => {
            let id = re!(r"(\d{18,19})").captures(&format!("{} {}", it.path, it.source_url)).map(|c| c[1].to_string());
            let Some(id) = id else { return false };
            let who = if it.handle.is_empty() { "i" } else { &it.handle };
            let Some(v) = ask(format!("https://www.tiktok.com/oembed?url={}", encode(&format!("https://www.tiktok.com/@{who}/video/{id}")))) else { return false };
            if let Some(t) = v["title"].as_str().filter(|t| t.trim().len() > 1) {
                it.title = t.trim().chars().take(140).collect();
            }
            if let Some(h) = v["author_unique_id"].as_str() {
                it.handle = h.into();
            }
            true
        }
        "YouTube" => {
            let id = re!(r"\[([A-Za-z0-9_-]{11})\]").captures(&it.path).or_else(|| re!(r"(?:v=|youtu\.be/|shorts/)([A-Za-z0-9_-]{11})").captures(&it.source_url)).map(|c| c[1].to_string());
            let Some(id) = id else { return false };
            let Some(v) = ask(format!("https://www.youtube.com/oembed?format=json&url={}", encode(&format!("https://youtu.be/{id}")))) else { return false };
            if let Some(t) = v["title"].as_str() {
                it.title = t.into();
            }
            it.handle = v["author_url"].as_str().and_then(|u| u.split_once("/@")).map(|u| u.1.to_string()).unwrap_or(text(&v["author_name"]));
            true
        }
        _ => false,
    }
}

// ---------------------------------------------------------------- the whole job

/// Read, identify and add one file. None if it cannot be read or that kind is switched off.
/// `born` is given by folder scans: when the file arrived.
pub fn ingest(db: &Db, prober: &Prober, path: &Path, cfg: &Settings, tidy: bool, born: Option<i64>) -> Option<Item> {
    // one spelling per file, whichever way its slashes lean
    let path = &std::path::absolute(path).unwrap_or(path.to_path_buf());
    let p = prober.probe(path)?;
    let mut it = offline(path, &origin(path), &p.tags, p.duration, p.has_video);
    (it.width, it.height, it.codec) = (p.width, p.height, p.codec.clone());
    it.thumb = p.thumb.as_ref().map(|t| t.to_string_lossy().into_owned()).unwrap_or_default();
    it.size = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0);
    if cfg.online {
        online(&mut it);
    }
    let wanted = match it.kind.as_str() {
        "movie" => cfg.want_movies,
        "episode" => cfg.want_shows,
        "song" => cfg.want_music,
        _ => cfg.want_clips,
    };
    if !wanted || born.is_some() && crate::import::is_sample(&it) {
        return None;
    }
    it.added_at = born.unwrap_or(now());
    it.id = db.put(&it).ok()?;
    if tidy && cfg.tidy_files {
        let root = std::path::absolute(&cfg.tidy_root).unwrap_or(PathBuf::from(&cfg.tidy_root));
        let to = tidy_path(&it, &root);
        if to != *path && crate::db::move_file(path, &to).is_ok() {
            it.moved_from = std::mem::replace(&mut it.path, to.to_string_lossy().into_owned());
            db.set_path(it.id, &it.path, &it.moved_from);
        }
    }
    Some(it)
}
/// Movies\The Avengers (2012)\The Avengers (2012).mkv
pub fn tidy_path(it: &Item, root: &Path) -> PathBuf {
    let safe = |s: &str| {
        let s: String = s.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { ' ' } else { c }).take(110).collect();
        let s = re!(r"\s+").replace_all(&s, " ").trim().trim_end_matches('.').trim().to_string();
        if s.is_empty() { "Untitled".to_string() } else { s }
    };
    let src = Path::new(&it.path);
    let e = src.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let (dir, name) = match it.kind.as_str() {
        "movie" => (root.join("Movies").join(safe(&it.headline())), safe(&it.headline())),
        "episode" => (root.join("Shows").join(safe(&it.show)).join(format!("Season {}", it.season)), safe(&it.headline())),
        "song" => (root.join("Music").join(safe(&it.artist)).join(safe(&it.album)), safe(&it.title)),
        _ => (root.join("Clips").join(safe(if it.platform.is_empty() { "Other" } else { &it.platform })), safe(&it.title)),
    };
    let mut out = dir.join(format!("{name}.{e}"));
    let mut n = 2;
    while out.exists() {
        out = dir.join(format!("{name} {n}.{e}"));
        n += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn go(name: &str, from: &str, mins: f64) -> Item {
        offline(Path::new(name), from, &Default::default(), mins * 60.0, !is_audio(Path::new(name)))
    }
    #[test]
    fn films() {
        let i = go("Harry Potter and the Prisoner of Azkaban (2004) 1080p.BRrip.scOrp.sujaidr (pimprg).mkv", "", 142.0);
        assert_eq!((i.kind.as_str(), i.title.as_str(), i.year), ("movie", "Harry Potter and the Prisoner of Azkaban", 2004));
        let i = go("Harry.Potter.and.the.Half.Blood.Prince.2009.1080p.BluRay.H264.AC3.DD5.1.mp4", "", 153.0);
        assert_eq!((i.kind.as_str(), i.title.as_str(), i.year), ("movie", "Harry Potter and the Half Blood Prince", 2009));
        let i = go("Blade.Runner.2049.2017.2160p.mkv", "", 163.0);
        assert_eq!((i.title.as_str(), i.year), ("Blade Runner 2049", 2017));
        assert_eq!(go("2012.mkv", "", 158.0).title, "2012");
        assert_eq!(go("Avengers 2017.mp4", "", 143.0).title, "Avengers");
    }
    #[test]
    fn shows() {
        let i = go("Breaking.Bad.S01E02.Cat's.in.the.Bag.1080p.mkv", "", 48.0);
        assert_eq!((i.kind.as_str(), i.show.as_str(), i.season, i.episode, i.title.as_str()), ("episode", "Breaking Bad", 1, 2, "Cat's in the Bag"));
        let i = go("The Office 3x07.avi", "", 22.0);
        assert_eq!((i.show.as_str(), i.season, i.episode), ("The Office", 3, 7));
        let i = go("C:/tv/Dark/Season 1/S01E01.mkv", "", 50.0);
        assert_eq!((i.show.as_str(), i.episode), ("Dark", 1));
    }
    #[test]
    fn songs() {
        let i = go("Drake - Hold On, We're Going Home.mp3", "", 3.8);
        assert_eq!((i.kind.as_str(), i.artist.as_str(), i.title.as_str()), ("song", "Drake", "Hold On, We're Going Home"));
        assert_eq!(go("EsDeeKid - 4 Raws (Official Audio).mp3", "", 2.0).title, "4 Raws");
    }
    #[test]
    fn clips() {
        // the address inside a downloader site's link, in base64
        let u = "https://dl.tvdl.app/?u=aHR0cHM6Ly92aWRlby50d2ltZy5jb20vYW1wbGlmeV92aWRlby8yMTM1OTY2NDMxMjgzOTQ1NDcyL3ZpZC9hdmMxLzEyODB4NzIwL3NQRHpPU3lMNTEycVFqZDQubXA0P3RhZz0xNA&n=x";
        let i = go("tvdl-x-trihxx-720p.mp4", u, 0.5);
        assert_eq!((i.kind.as_str(), i.platform.as_str(), i.handle.as_str()), ("clip", "X", "trihxx"));
        assert!(i.made_at > unix(2026, 1, 1), "{}", i.made_at);
        assert!(i.title.eq("X clip by @trihxx"), "{}", i.title);
        let i = go("ssstik.io_@scout2015_1699999999999.mp4", "", 0.3);
        assert_eq!((i.platform.as_str(), i.handle.as_str(), crate::db::date(i.made_at).as_str()), ("TikTok", "scout2015", "14 Nov 2023"));
        let i = go("6718335390845095173.mp4", "", 0.3);
        assert_eq!(i.platform, "TikTok");
        let i = go("Me at the zoo [jNQXAC9IVRw].mp4", "", 0.3);
        assert_eq!((i.platform.as_str(), i.title.as_str()), ("YouTube", "Me at the zoo"));
        let i = go("Madden Nfl 26 2026.08.23 - 18.47.29.10.DVR.mp4", "", 0.5);
        assert_eq!((i.platform.as_str(), i.title.as_str(), crate::db::date(i.made_at).as_str()), ("Capture", "Madden Nfl 26", "23 Aug 2026"));
        assert_eq!(go("PIXL x Claude phone.mp4", "", 1.0).kind, "video");
    }
    #[test]
    fn tidy_names_are_safe() {
        let i = Item { kind: "song".into(), title: "What? / Why: \"A\"".into(), artist: "AC/DC..".into(), path: "a.mp3".into(), ..Default::default() };
        let p = tidy_path(&i, Path::new("C:/none"));
        assert!(p.ends_with("Music/AC DC/Untitled/What Why A.mp3"), "{p:?}");
    }
}
