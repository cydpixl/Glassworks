//! The phone's end of the line. Nothing sits between the two: the phone knows from the QR code where this PC is, its
//! certificate and a secret, so it can call without a server introducing them. The PC never calls; it only answers
//! those who know the secret. The first offer is one both sides can write down alone (a data channel); the picture is
//! agreed on through that channel.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use str0m::change::SdpOffer;
use str0m::channel::{ChannelConfig, ChannelId};
use str0m::config::DtlsCert;
use str0m::ice::IceCreds;
use str0m::media::{KeyframeRequestKind, Mid};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc};

const DUMMY: &str = "a=ice-ufrag:{U}\r\na=ice-pwd:0000000000000000000000000000\r\na=fingerprint:sha-256 {F}\r\n";

/// What makes this PC this PC to a phone. Kept, so that a phone that knows it can come back.
#[derive(Serialize, Deserialize, Clone)]
pub struct Identity {
    user: String,
    pass: String,
    cert: Vec<u8>,
    key: Vec<u8>,
    pub port: u16,
}
fn b64(bytes: &[u8], url: bool) -> String {
    let set: &[u8; 64] = if url { b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_" } else { b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/" };
    let mut s = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            s.push(set[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    s
}
impl Identity {
    pub fn new() -> Identity {
        let c = str0m::crypto::from_feature_flags();
        let cert = c.dtls_provider.generate_certificate().expect("a certificate");
        let mut r = [0u8; 24];
        for b in r.chunks_mut(8) {
            // the library's own random source: a fresh credential is random text
            let t = IceCreds::new();
            let h = c.sha256_provider.sha256(format!("{}{}", t.ufrag, t.pass).as_bytes());
            b.copy_from_slice(&h[..b.len()]);
        }
        Identity { user: b64(&r[..6], false), pass: b64(&r[6..], false), cert: cert.certificate, key: cert.private_key, port: 47811 }
    }
    /// What the QR code carries after the page's address.
    pub fn code(&self, at: &[Ipv4Addr]) -> String {
        let c = str0m::crypto::from_feature_flags();
        let mut b = vec![1u8];
        b.extend(c.sha256_provider.sha256(&self.cert));
        b.extend(self.port.to_be_bytes());
        for a in at.iter().take(4) {
            b.extend(a.octets());
        }
        // both are 4 characters per 3 bytes, so they go in as they are
        format!("{}.{}.{}", b64(&b, true), self.user, self.pass).replace('+', "-").replace('/', "_")
    }
}

pub enum News {
    Here,
    /// one H.264 picture; false if something before it was lost
    Picture(Arc<[u8]>, bool),
    Said(String),
    Gone,
}
pub enum Ask {
    Say(String),
    Fresh,
    Drop,
    /// answer to these credentials from now on
    Become(Box<Identity>),
}

struct Peer {
    user: String,
    rtc: Rtc,
    ch: ChannelId,
    open: bool,
    mid: Option<Mid>,
    born: Instant,
    due: Instant,
    say: VecDeque<String>,
}
fn stun_user(d: &[u8]) -> Option<(&str, &str)> {
    if d.len() < 20 || d[..2] != [0, 1] || d[4..8] != [0x21, 0x12, 0xA4, 0x42] {
        return None;
    }
    let mut i = 20;
    while i + 4 <= d.len() {
        let (k, n) = (u16::from_be_bytes([d[i], d[i + 1]]), u16::from_be_bytes([d[i + 2], d[i + 3]]) as usize);
        if k == 6 {
            return std::str::from_utf8(d.get(i + 4..i + 4 + n)?).ok()?.split_once(':');
        }
        i += 4 + n.div_ceil(4) * 4;
    }
    None
}
/// The session part of every offer: what the phone really says there is known from the secret, or checked by it.
fn dummy(user: &str) -> String {
    DUMMY.replace("{U}", user).replace("{F}", &["00"; 32].join(":"))
}
/// The phone's offer, with its credentials as the first made-up offer had them, else it would look like a restart.
fn tidy(sdp: &str, user: &str) -> String {
    let mut s = String::new();
    for l in sdp.lines().map(str::trim_end) {
        if l.starts_with("a=ice-ufrag:") {
            s += &dummy(user);
        } else if !(l.is_empty() || l.starts_with("a=ice-pwd:") || l.starts_with("a=fingerprint:") || l.contains("urn:3gpp:video-orientation") || l.starts_with("a=candidate") || l == "a=end-of-candidates") {
            s += l;
            s += "\r\n";
        }
    }
    s
}
/// The level says how large a picture we take. Phones offer 3.1, which would end at 720p.
fn raise(sdp: &str) -> String {
    let mut s = sdp.to_string();
    let mut from = 0;
    while let Some(i) = s[from..].find("profile-level-id=") {
        let at = from + i + 17;
        if s.is_char_boundary(at + 6) && s.len() >= at + 6 {
            s.replace_range(at + 4..at + 6, "34");
        }
        from = at;
    }
    s
}
impl Peer {
    fn new(id: &Identity, user: &str, at: SocketAddr) -> Option<Peer> {
        let now = Instant::now();
        let mut rtc = Rtc::builder()
            .set_ice_lite(true)
            .set_fingerprint_verification(false)
            .set_local_ice_credentials(IceCreds { ufrag: id.user.clone(), pass: id.pass.clone() })
            .set_dtls_cert(DtlsCert { certificate: id.cert.clone(), private_key: id.key.clone() })
            .clear_codecs()
            .enable_h264(true)
            .set_reordering_size_video(60)
            .build(now);
        rtc.add_local_candidate(Candidate::host(at, "udp").ok()?)?;
        let offer = format!("v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\nc=IN IP4 0.0.0.0\r\n{}a=setup:active\r\na=mid:0\r\na=sctp-port:5000\r\na=max-message-size:262144\r\n", dummy(user));
        rtc.sdp_api().accept_offer(SdpOffer::from_sdp_string(&offer).ok()?).ok()?;
        let ch = rtc.direct_api().create_data_channel(ChannelConfig { label: "glint".into(), negotiated: Some(0), ..Default::default() });
        Some(Peer { user: user.into(), rtc, ch, open: false, mid: None, born: now, due: now, say: VecDeque::new() })
    }
    fn send(&mut self) {
        while self.open
            && let Some(s) = self.say.front()
        {
            match self.rtc.channel(self.ch).map(|mut c| c.write(false, s.as_bytes())) {
                Some(Ok(true)) => drop(self.say.pop_front()),
                _ => return,
            }
        }
    }
    fn heard(&mut self, s: &str) -> bool {
        #[derive(Deserialize)]
        struct M {
            offer: Option<String>,
        }
        let Some(o) = serde_json::from_str::<M>(s).ok().and_then(|m| m.offer) else { return false };
        let a = SdpOffer::from_sdp_string(&tidy(&o, &self.user)).map_err(|e| e.to_string()).and_then(|o| self.rtc.sdp_api().accept_offer(o).map_err(|e| e.to_string()));
        self.say.push_back(match a {
            Ok(a) => serde_json::json!({ "answer": raise(&a.to_sdp_string()) }).to_string(),
            Err(e) => serde_json::json!({ "error": e }).to_string(),
        });
        true
    }
    fn fresh(&mut self) {
        if let Some(m) = self.mid
            && let Some(mut w) = self.rtc.writer(m)
        {
            let _ = w.request_keyframe(None, KeyframeRequestKind::Pli);
        }
    }
}

pub struct Net {
    pub ask: Sender<Ask>,
    pub news: Receiver<News>,
    /// with the port it really got
    pub id: Identity,
}
pub fn start(mut id: Identity, wake: impl Fn() + Send + 'static) -> std::io::Result<Net> {
    // its own port, or any other if somebody has it: the code then says which
    // tests stay on this PC, where the firewall has nothing to ask
    let on = if std::env::var_os("GLINT_SCRIPT").is_some() { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
    let s = UdpSocket::bind((on, id.port)).or_else(|_| UdpSocket::bind((on, 0)))?;
    id.port = s.local_addr()?.port();
    let mine = id.clone();
    let ((ask, asked), (tell, news)) = (channel(), channel());
    std::thread::Builder::new().name("net".into()).spawn(move || run(s, id, asked, tell, wake))?;
    Ok(Net { ask, news, id: mine })
}
fn run(s: UdpSocket, mut id: Identity, asked: Receiver<Ask>, tell: Sender<News>, wake: impl Fn()) {
    // the address is only a name between us and the library: the socket listens on all of them
    let here = SocketAddr::from(([10, 0, 0, 1], s.local_addr().map_or(1, |a| a.port())));
    let mut peers: Vec<Peer> = vec![];
    let mut buf = vec![0u8; 2048];
    let mut shown: Option<String> = None;
    let tell = |n: News| {
        let _ = tell.send(n);
        wake();
    };
    loop {
        for a in asked.try_iter() {
            match a {
                Ask::Say(t) => peers.iter_mut().filter(|p| p.open).for_each(|p| p.say.push_back(t.clone())),
                Ask::Fresh => peers.iter_mut().for_each(Peer::fresh),
                Ask::Drop => peers.iter_mut().for_each(|p| p.rtc.disconnect()),
                Ask::Become(i) => {
                    id = *i;
                    shown = None;
                    tell(News::Gone);
                    peers.iter_mut().for_each(|p| p.rtc.disconnect());
                }
            }
        }
        let mut newest = None;
        for p in &mut peers {
            p.send();
            loop {
                match p.rtc.poll_output() {
                    Ok(Output::Timeout(t)) => {
                        p.due = t;
                        break;
                    }
                    Ok(Output::Transmit(t)) => drop(s.send_to(&t.contents, t.destination)),
                    Ok(Output::Event(e)) => match e {
                        Event::ChannelOpen(..) => {
                            p.open = true;
                            newest = Some(p.user.clone());
                            tell(News::Here);
                        }
                        Event::ChannelData(d) => {
                            if let Ok(t) = std::str::from_utf8(&d.data)
                                && !p.heard(t)
                            {
                                tell(News::Said(t.into()));
                            }
                            p.send();
                        }
                        Event::ChannelClose(_) => p.rtc.disconnect(),
                        Event::MediaAdded(m) => p.mid = Some(m.mid),
                        Event::MediaData(m) if p.open => {
                            if !m.contiguous {
                                p.fresh();
                            }
                            tell(News::Picture(m.data, m.contiguous));
                        }
                        Event::IceConnectionStateChange(str0m::IceConnectionState::Disconnected) => p.rtc.disconnect(),
                        _ => {}
                    },
                    Err(_) => {
                        p.rtc.disconnect();
                        break;
                    }
                }
            }
        }
        // one phone at a time: the one that came last
        if let Some(n) = newest {
            shown = Some(n.clone());
            peers.iter_mut().filter(|p| p.open && p.user != n).for_each(|p| p.rtc.disconnect());
        }
        peers.retain(|p| p.rtc.is_alive() && (p.open || p.born.elapsed() < Duration::from_secs(12)));
        if shown.as_ref().is_some_and(|u| !peers.iter().any(|p| p.user == *u)) {
            shown = None;
            tell(News::Gone);
        }

        let now = Instant::now();
        // questions from the window wait at most this long
        let due = peers.iter().map(|p| p.due).min().unwrap_or(now + Duration::from_millis(200)).min(now + Duration::from_millis(if peers.is_empty() { 200 } else { 20 }));
        let _ = s.set_read_timeout(Some(due.saturating_duration_since(now).max(Duration::from_millis(1))));
        if let Ok((n, from)) = s.recv_from(&mut buf) {
            let now = Instant::now();
            if let Ok(contents) = buf[..n].try_into() {
                let input = Input::Receive(now, Receive { proto: Protocol::Udp, source: from, destination: here, contents });
                let mut to = peers.iter().position(|p| p.rtc.accepts(&input));
                if to.is_none()
                    && let Some((_, theirs)) = stun_user(&buf[..n]).filter(|(us, th)| *us == id.user && th.len() <= 256 && th.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/'))
                    && peers.len() < 6
                    && !peers.iter().any(|p| p.user == theirs)
                    && let Some(p) = Peer::new(&id, theirs, here)
                    // the secret signs each knock: without it nobody gets this far
                    && p.rtc.accepts(&input)
                {
                    peers.push(p);
                    to = Some(peers.len() - 1);
                }
                if let Some(i) = to
                    && peers[i].rtc.handle_input(input).is_err()
                {
                    peers[i].rtc.disconnect();
                }
            }
        }
        let now = Instant::now();
        for p in peers.iter_mut().filter(|p| p.due <= now) {
            if p.rtc.handle_input(Input::Timeout(now)).is_err() {
                p.rtc.disconnect();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn knocks() {
        assert_eq!(stun_user(b"hello"), None);
        let mut d = vec![0, 1, 0, 12, 0x21, 0x12, 0xA4, 0x42];
        d.extend([0; 12]);
        d.extend([0, 6, 0, 5]);
        d.extend(b"ab:cd\0\0\0");
        assert_eq!(stun_user(&d), Some(("ab", "cd")));
        d.truncate(26);
        assert_eq!(stun_user(&d), None);
    }
    #[test]
    fn levels() {
        assert_eq!(raise("a=fmtp:1 profile-level-id=42e01f;x=1\r\nprofile-level-id=640c1f"), "a=fmtp:1 profile-level-id=42e034;x=1\r\nprofile-level-id=640c34");
        assert_eq!(raise("profile-level-id=42"), "profile-level-id=42");
    }
    #[test]
    fn letters() {
        assert_eq!(b64(b"Man", false), "TWFu");
        assert_eq!(b64(b"Ma", false), "TWE");
    }
}
