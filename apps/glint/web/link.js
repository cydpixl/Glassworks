// The line to the PC. The code from the PC holds its addresses, its certificate's fingerprint and a secret, which is all
// a browser needs to call it: the answer a server would normally carry back is written here.
const bytes = s => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/')), c => c.charCodeAt(0));

export function read(code) {
  const [head, user, pass] = (code || '').replace(/^#/, '').split('.');
  if (!pass || user.length !== 8 || pass.length !== 24 || !/^[\w-]+$/.test(head + user + pass)) return null;
  let b;
  try { b = bytes(head); } catch { return null; }
  if (b[0] !== 1 || b.length < 39 || (b.length - 35) % 4) return null;
  const at = [];
  for (let i = 35; i < b.length; i += 4) at.push([...b.slice(i, i + 4)].join('.'));
  const ice = s => s.replace(/-/g, '+').replace(/_/g, '/');
  return { print: [...b.slice(1, 33)].map(x => x.toString(16).padStart(2, '0').toUpperCase()).join(':'), port: b[33] << 8 | b[34], at, user: ice(user), pass: ice(pass) };
}

const answer = to => ['v=0', 'o=- 1 1 IN IP4 127.0.0.1', 's=-', 't=0 0', 'a=group:BUNDLE 0', 'a=ice-lite',
  'm=application 9 UDP/DTLS/SCTP webrtc-datachannel', 'c=IN IP4 0.0.0.0', 'a=ice-ufrag:' + to.user, 'a=ice-pwd:' + to.pass,
  'a=fingerprint:sha-256 ' + to.print, 'a=setup:passive', 'a=mid:0', 'a=sctp-port:5000', 'a=max-message-size:262144',
  ...to.at.map((a, i) => `a=candidate:${i + 1} 1 udp ${2130706431 - i * 256} ${a} ${to.port} typ host`), 'a=end-of-candidates', ''].join('\r\n');

export class Link extends EventTarget {
  constructor(to) {
    super();
    this.to = to;
    this.pc = null;
    this.up = false;
  }
  tell(name, detail) { this.dispatchEvent(new CustomEvent(name, { detail })); }
  async call(track, stream) {
    this.end();
    const pc = this.pc = new RTCPeerConnection({ iceServers: [], bundlePolicy: 'max-bundle' });
    const ch = this.ch = pc.createDataChannel('glint', { negotiated: true, id: 0 });
    const mine = () => this.pc === pc;
    const gone = () => {
      if (!mine()) return;
      this.end();
      this.tell('down');
    };
    this.wait = setTimeout(gone, 6000);
    ch.onclose = gone;
    pc.onconnectionstatechange = () => {
      if (!mine()) return;
      clearTimeout(this.lost);
      if (pc.connectionState === 'failed' || pc.connectionState === 'closed') gone();
      // a short gap in the Wi-Fi heals by itself
      else if (pc.connectionState === 'disconnected') this.lost = setTimeout(gone, 3000);
    };
    ch.onmessage = async e => {
      const m = JSON.parse(e.data);
      if (m.answer) {
        await pc.setRemoteDescription({ type: 'answer', sdp: m.answer });
        clearTimeout(this.wait);
        this.up = true;
        this.tell('up');
      } else if (m.error) {
        this.tell('trouble', m.error);
      } else this.tell('said', m);
    };
    ch.onopen = async () => {
      const t = pc.addTransceiver(track, { direction: 'sendonly', streams: [stream] });
      this.sender = t.sender;
      const h264 = (RTCRtpSender.getCapabilities('video')?.codecs || []).filter(c => /h264/i.test(c.mimeType));
      if (!h264.length) return this.tell('trouble', 'h264');
      // high profile first: the same picture in fewer bits
      const rank = c => /profile-level-id=64/i.test(c.sdpFmtpLine) ? 0 : /profile-level-id=4d/i.test(c.sdpFmtpLine) ? 1 : 2;
      const mode = c => /packetization-mode=1/.test(c.sdpFmtpLine) ? 0 : 1;
      h264.sort((a, b) => mode(a) - mode(b) || rank(a) - rank(b));
      t.setCodecPreferences?.(h264);
      await pc.setLocalDescription(await pc.createOffer());
      ch.send(JSON.stringify({ offer: pc.localDescription.sdp }));
    };
    await pc.setLocalDescription(await pc.createOffer());
    await pc.setRemoteDescription({ type: 'answer', sdp: answer(this.to) });
  }
  say(m) {
    if (this.up && this.ch.readyState === 'open') this.ch.send(JSON.stringify(m));
  }
  async swap(track) { await this.sender?.replaceTrack(track); }
  async tune({ bits, fps, rest }) {
    if (!this.sender) return;
    const p = this.sender.getParameters();
    if (!p.encodings?.length) return;
    p.encodings[0].maxBitrate = bits;
    if (fps) p.encodings[0].maxFramerate = fps;
    // nobody looks at the PC: nothing is sent, and the phone stays cool
    p.encodings[0].active = !rest;
    p.degradationPreference = 'maintain-resolution';
    try { await this.sender.setParameters(p); } catch { /* keeps what it had */ }
  }
  async stats() {
    const o = {};
    if (this.sender) for (const r of (await this.sender.getStats()).values()) {
      if (r.type === 'outbound-rtp') Object.assign(o, { w: r.frameWidth, h: r.frameHeight, fps: r.framesPerSecond, bytes: r.bytesSent, limit: r.qualityLimitationReason });
      if (r.type === 'candidate-pair' && r.nominated) Object.assign(o, { rtt: r.currentRoundTripTime, room: r.availableOutgoingBitrate });
    }
    return o;
  }
  end() {
    clearTimeout(this.wait);
    clearTimeout(this.lost);
    const pc = this.pc;
    this.pc = null;
    this.up = false;
    this.sender = null;
    pc?.close();
  }
}
