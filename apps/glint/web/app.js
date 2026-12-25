// The phone's side: the camera, everything that can be set on it, and the way back to the PC when the line breaks.
import { Link, read } from './link.js';

const $ = id => document.getElementById(id);
const I = {
  user: '\u{e4c2}', flash: '\u{e246}', flip: '\u{e7a4}', gear: '\u{e434}', hide: '\u{e224}', moon: '\u{e330}', x: '\u{e4f6}', pen: '\u{e3b4}', check: '\u{e182}',
  camera: '\u{e10e}', ultra: '\u{e0a2}', tele: '\u{ea64}', auto: '\u{e00a}',
};
const keep = {
  get(k, d) { try { return JSON.parse(localStorage.getItem('glint.' + k)) ?? d; } catch { return d; } },
  set(k, v) { try { v === null ? localStorage.removeItem('glint.' + k) : localStorage.setItem('glint.' + k, JSON.stringify(v)); } catch { /* private window */ } },
};
const id = keep.get('id') || [...crypto.getRandomValues(new Uint8Array(12))].map(b => b.toString(16).padStart(2, '0')).join('');
keep.set('id', id);

const iOS = /iPhone|iPad|iPod/.test(navigator.userAgent) || navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1;
if (!iOS) {
  // on an iPhone the page's own address, with the PC in it, is what the home screen has to keep
  const m = document.createElement('link');
  m.rel = 'manifest';
  m.href = 'manifest.webmanifest';
  document.head.append(m);
}

let to = read(location.hash) ? location.hash.slice(1) : keep.get('pc');
let link = null, stream = null, track = null, caps = {};
let cams = [], names = {}, cam = keep.get('cam'), zoom = 1, torch = false, exposure = 0;
let want = { lines: 1080, fps: 30, bits: 12e6 };
let pc = keep.get('pcname', ''), used = null, now = {}, rest = false, gone = false, opening = null, tries = 0, again = 0;

// ------------------------------------------------------------ words

function say(text, long) {
  const n = $('note');
  n.textContent = text;
  n.hidden = true;
  void n.offsetWidth;
  n.hidden = false;
  clearTimeout(say.t);
  say.t = setTimeout(() => n.hidden = true, long ? 6000 : 2200);
}
function hello(words, button, act) {
  document.body.className = 'start';
  $('words').textContent = words;
  $('go').hidden = !button;
  $('go').textContent = button || '';
  $('go').onclick = act;
}
function status() {
  const s = $('status');
  const up = link?.up;
  s.className = 'glass pill ' + (up ? used ? 'used' : 'up' : 'wait');
  s.lastElementChild.textContent = up ? used || pc || 'Connected' : pc ? 'Looking for ' + pc : 'Connecting';
}

// ------------------------------------------------------------ cameras

function kind(label, facing) {
  const l = label.toLowerCase();
  if (facing === 'user' || /front|user|selfie|facetime|frontal|avant|vorder/.test(l)) return 'front';
  if (/ultra/.test(l)) return 'ultra';
  if (/tele/.test(l)) return 'tele';
  if (/dual|triple|doble|double|doppel|dreifach/.test(l)) return 'auto';
  if (/desk/.test(l)) return 'other';
  return 'main';
}
async function find() {
  const all = (await navigator.mediaDevices.enumerateDevices()).filter(d => d.kind === 'videoinput');
  const list = all.map((d, i) => ({ id: d.deviceId, label: d.label || 'Camera ' + (i + 1), kind: kind(d.label, d.getCapabilities?.().facingMode?.[0]) }));
  // phones that do not say what a lens is: the first on the back is the main one
  let main = 0;
  for (const c of list) if (c.kind === 'main' && main++ && /facing back/.test(c.label)) c.kind = 'other';
  for (const c of list) if (c.kind === 'other' && /facing back/.test(c.label)) c.label = 'Back ' + (list.filter(o => /back/i.test(o.label)).indexOf(c) + 1) + ' · ' + c.label.split(',')[0];
  // others keep the wide lens behind the zoom of the main one
  const z = caps.zoom;
  const real = list.find(c => c.id === track?.getSettings().deviceId);
  if (z && z.min < 0.95 && real && real.kind === 'main' && !list.some(c => c.kind === 'ultra')) list.unshift({ id: 'wide:' + real.id, label: 'Wide end of ' + real.label, kind: 'ultra', zoom: z.min });
  else for (const c of cams) if (c.zoom && list.some(o => 'wide:' + o.id === c.id)) list.unshift(c);
  const order = { ultra: 0, main: 1, other: 2, tele: 3, auto: 4, front: 5 };
  list.sort((a, b) => order[a.kind] - order[b.kind]);
  cams = list;
  draw();
}
const plain = { ultra: 'Ultra wide', main: 'Main', tele: 'Telephoto', front: 'Front', auto: 'Every lens' };
const called = c => names[c.label] || plain[c.kind] || c.label;
function current() {
  const real = track?.getSettings().deviceId || cam;
  const wide = cams.find(c => c.zoom && c.id === 'wide:' + real);
  return wide && zoom < 0.95 ? wide.id : real;
}

async function open(which) {
  // one at a time: phones have a single camera pipe
  while (opening) await opening.catch(() => {});
  return opening = (async () => {
    const c = cams.find(c => c.id === which);
    const device = which?.replace(/^wide:/, '');
    if (c?.zoom && track?.readyState === 'live' && track.getSettings().deviceId === device) return void await setZoom(c.zoom);
    const near = { width: { ideal: Math.round(want.lines * 16 / 9) }, height: { ideal: want.lines }, frameRate: { ideal: want.fps } };
    stream?.getTracks().forEach(t => t.stop());
    const asks = [device && { ...near, deviceId: { exact: device } }, { ...near, facingMode: { ideal: 'environment' } }, true].filter(Boolean);
    let s, trouble;
    for (const video of asks) {
      try { s = await navigator.mediaDevices.getUserMedia({ video, audio: false }); break; } catch (e) {
        trouble = e;
        if (e.name === 'NotAllowedError') break;
      }
    }
    if (!s) throw trouble;
    stream = s;
    track = s.getVideoTracks()[0];
    track.contentHint = 'motion';
    track.onended = () => { if (track?.readyState === 'ended' && !document.hidden) wake(); };
    caps = track.getCapabilities?.() || {};
    const st = track.getSettings();
    zoom = st.zoom || 1;
    torch = false;
    exposure = st.exposureCompensation || 0;
    const v = $('video');
    v.srcObject = s;
    v.play().catch(() => {});
    if (link?.up) {
      await link.swap(track);
      await tune();
    }
    if (c?.zoom) await setZoom(c.zoom);
    else if (caps.zoom && caps.zoom.min < 1 && zoom < 1) await setZoom(1);
    keep.set('cam', cam = which || st.deviceId);
    await find();
    state();
  })().finally(() => opening = null);
}
async function use(which) {
  if (!cams.some(c => c.id === which)) return;
  try { await open(which); } catch (e) { refuse(e); }
}
function turn() {
  const c = cams.find(c => c.id === current());
  const front = c?.kind === 'front';
  const next = front ? cams.find(c => c.id === turn.back) || cams.find(c => c.kind === 'main') || cams.find(c => c.kind !== 'front') : cams.find(c => c.kind === 'front');
  if (!front && c) turn.back = c.id;
  if (next) use(next.id);
}
const put = c => track?.applyConstraints({ advanced: [c] });
async function setZoom(z) {
  if (!caps.zoom) return;
  zoom = Math.min(caps.zoom.max, Math.max(caps.zoom.min, z));
  // the newest wish counts; those in between are left out
  if (setZoom.busy) return void (setZoom.next = true);
  setZoom.busy = true;
  try { do { setZoom.next = false; await put({ zoom }); } while (setZoom.next); } catch { /* the lens is at its end */ } finally { setZoom.busy = false; }
  draw();
  state();
}
async function setTorch(on) {
  if (!caps.torch) return;
  try { await put({ torch: torch = !!on }); } catch { torch = false; }
  draw();
  state();
}
async function setExposure(e) {
  if (!caps.exposureCompensation) return;
  exposure = e;
  try { await put({ exposureMode: 'continuous', exposureCompensation: e }); } catch { /* not on this lens */ }
  draw();
  state();
}
async function focus(x, y) {
  if (!caps.focusMode?.includes('single-shot') || !('pointsOfInterest' in navigator.mediaDevices.getSupportedConstraints())) return;
  const r = $('ring');
  r.style.left = x + 'px';
  r.style.top = y + 'px';
  r.hidden = true;
  void r.offsetWidth;
  r.hidden = false;
  try { await put({ focusMode: 'single-shot', pointsOfInterest: [{ x: x / innerWidth, y: y / innerHeight }] }); } catch { /* it finds its own */ }
}
function refuse(e) {
  const n = e?.name;
  if (n === 'NotAllowedError') hello(iOS ? 'Allow the camera: tap the page menu in the address bar, then Website Settings, Camera, Allow' : 'Allow the camera for this page in your browser', 'Try again', begin);
  else if (n === 'NotReadableError' || n === 'AbortError') hello('Another app is using the camera', 'Try again', begin);
  else hello('No camera was found', 'Try again', begin);
}

// ------------------------------------------------------------ the PC

function state() {
  clearTimeout(state.t);
  state.t = setTimeout(async () => {
    if (!link?.up) return;
    const s = track?.getSettings() || {};
    const range = c => c && c.max > c.min ? [c.min, Math.min(c.max, 1000), c.step || 0.1] : null;
    let battery = null;
    try { battery = (await navigator.getBattery?.())?.level ?? null; } catch { /* not told */ }
    link?.say({ state: { cam: current() || '', zoom, zooms: range(caps.zoom), exposure, exposures: range(caps.exposureCompensation), torch, light: !!caps.torch, w: s.width || 0, h: s.height || 0, fps: Math.round(s.frameRate || 0), battery, away: document.hidden } });
  }, 60);
}
async function device() {
  if (/iPad/.test(navigator.userAgent) || iOS && !/iPhone/.test(navigator.userAgent)) return 'iPad';
  if (iOS) return 'iPhone';
  try {
    const m = (await navigator.userAgentData?.getHighEntropyValues(['model']))?.model;
    if (m) return m;
  } catch { /* older */ }
  return /Android/.test(navigator.userAgent) ? 'Android' : 'Camera';
}
async function introduce() {
  link.say({ hello: { id, device: await device(), cams: cams.map(({ id, label, kind }) => ({ id, label, kind })) } });
  state();
}
const tune = () => link?.tune({ bits: want.bits, fps: want.fps, rest });
async function call() {
  clearTimeout(again);
  if (!to || document.hidden || gone || !track) return;
  const code = read(to);
  if (!code) return;
  link?.end();
  const l = link = new Link(code);
  l.addEventListener('up', async () => {
    tries = 0;
    keep.set('pc', to);
    rest = false;
    await l.swap(track);
    await tune();
    introduce();
    status();
  });
  l.addEventListener('down', () => {
    if (link !== l) return;
    used = null;
    now = {};
    draw();
    status();
    clearTimeout(again);
    again = setTimeout(call, Math.min(4000, 300 * 2 ** tries++));
    if (tries === 5) say(pc ? `Is Glint open on ${pc}, and the phone on the same Wi-Fi?` : 'Is the phone on the same Wi-Fi as the PC?', true);
  });
  l.addEventListener('trouble', e => say(e.detail === 'h264' ? 'This browser cannot send the picture. Try Chrome or Safari' : 'The PC did not take the picture: ' + e.detail, true));
  l.addEventListener('said', e => heard(e.detail));
  status();
  try { await l.call(track, stream); } catch { l.end(); l.tell('down'); }
}
async function heard(m) {
  if (m.pc) keep.set('pcname', pc = m.pc);
  if ('used' in m) used = m.used ? m.used + ' is watching' : null;
  if (m.names) names = m.names;
  if (m.now) now = m.now;
  if (m.bye) {
    gone = true;
    hello('Disconnected', 'Connect', () => { gone = false; begin(); });
    return;
  }
  if ('rest' in m) {
    rest = m.rest;
    tune();
  }
  const s = m.set;
  if (s) {
    if ('cam' in s) await use(s.cam);
    if ('zoom' in s) setZoom(s.zoom);
    if ('torch' in s) setTorch(s.torch);
    if ('exposure' in s) setExposure(s.exposure);
    if ('dim' in s && s.dim !== heard.dim) dark(heard.dim = s.dim);
    if ('lines' in s || 'fps' in s || 'bits' in s) {
      const was = want;
      want = { ...want, ...Object.fromEntries(['lines', 'fps', 'bits'].filter(k => k in s).map(k => [k, s[k]])) };
      if (was.lines !== want.lines || was.fps !== want.fps) await size();
      tune();
    }
  }
  status();
  draw();
}
async function size() {
  try {
    await track.applyConstraints({ width: { ideal: Math.round(want.lines * 16 / 9) }, height: { ideal: want.lines }, frameRate: { ideal: want.fps } });
    // new sizes put the lens back on some phones
    if (caps.zoom && zoom !== 1) await put({ zoom });
    if (torch) await put({ torch });
  } catch { await use(current()); }
  state();
}

// ------------------------------------------------------------ staying awake, coming back

async function awake() {
  try { awake.lock = awake.lock && !awake.lock.released ? awake.lock : await navigator.wakeLock?.request('screen'); } catch { /* battery saver */ }
}
async function wake() {
  if (document.hidden || gone || document.body.className !== 'shown') return;
  awake();
  if (!track || track.readyState === 'ended' || track.muted) {
    try { await open(cam); } catch (e) { return refuse(e); }
  }
  $('video').play().catch(() => {});
  if (!link?.up) { tries = 0; call(); } else state();
}
document.addEventListener('visibilitychange', () => {
  if (document.hidden) link?.say({ state: { away: true, cam: current() || '', zoom } });
  // a phone needs a moment before it gives the camera back
  else setTimeout(wake, 250);
});
addEventListener('online', wake);
addEventListener('pageshow', e => e.persisted && wake());
addEventListener('pagehide', () => link?.say({ state: { away: true, cam: current() || '', zoom } }));
addEventListener('hashchange', () => {
  if (!read(location.hash)) return;
  to = location.hash.slice(1);
  gone = false;
  begin();
});
navigator.mediaDevices?.addEventListener?.('devicechange', async () => { await find(); if (link?.up) introduce(); });

async function begin() {
  if (!to) return hello('Open Glint on your PC and scan the code with this phone');
  if (!navigator.mediaDevices?.getUserMedia || !window.RTCPeerConnection) return hello('Open this page in Safari or Chrome');
  $('go').hidden = true;
  $('words').textContent = 'One moment';
  try { await open(cam); } catch (e) { return refuse(e); }
  document.body.className = 'shown';
  awake();
  draw();
  call();
}

// ------------------------------------------------------------ what is seen

function mark(c) {
  if (names[c.label]) return [names[c.label].slice(0, 12)];
  const twin = cams.filter(o => o.kind === c.kind).indexOf(c);
  if (c.kind === 'front' && !twin) return [I.user, true];
  if (c.kind === 'ultra') return ['0.5×'];
  if (c.kind === 'main' && !twin) return ['1×'];
  if (c.kind === 'tele') return ['Tele'];
  return [String(cams.indexOf(c) + 1)];
}
function button(cls, text, label, act) {
  const b = document.createElement('button');
  b.className = cls;
  b.textContent = text;
  b.setAttribute('aria-label', label);
  b.onclick = act;
  return b;
}
function draw() {
  const at = current();
  const on = cams.find(c => c.id === at);
  $('video').classList.toggle('mirror', on?.kind === 'front' && keep.get('mirror', true));
  const lens = cams.filter(c => c.kind !== 'auto');
  const key = JSON.stringify([lens.map(c => [c.id, mark(c)]), at]);
  if (key !== draw.key) {
    draw.key = key;
    $('lens').replaceChildren(...lens.map(c => {
      const [t, glyph] = mark(c);
      return button((glyph ? 'i ' : '') + (c.id === at ? 'on' : ''), t, called(c), () => use(c.id));
    }));
    $('lens').hidden = lens.length < 2;
    $('lens').querySelector('.on')?.scrollIntoView({ inline: 'center', block: 'nearest' });
  }
  const list = JSON.stringify([cams, names, at, draw.naming]);
  if (list !== draw.list) {
    draw.list = list;
    $('cams').replaceChildren(...cams.map(c => {
      const li = document.createElement('li');
      li.className = c.id === at ? 'on' : '';
      if (draw.naming === c.label) {
        const f = document.createElement('input');
        f.value = called(c);
        f.maxLength = 24;
        f.enterKeyHint = 'done';
        const done = () => {
          if (draw.naming !== c.label) return;
          draw.naming = null;
          const n = f.value.trim();
          if (n && n !== plain[c.kind]) names[c.label] = n; else delete names[c.label];
          link?.say({ name: [c.label, names[c.label] || ''] });
          draw();
        };
        f.onblur = done;
        f.onkeydown = e => e.key === 'Enter' && done();
        li.append(f, button('pen i', I.check, 'Done', done));
        requestAnimationFrame(() => { f.focus(); f.select(); });
        return li;
      }
      const b = button('use', '', called(c), () => use(c.id));
      const g = document.createElement('span');
      g.className = 'i';
      g.textContent = { front: I.user, ultra: I.ultra, tele: I.tele, auto: I.auto }[c.kind] || I.camera;
      const n = document.createElement('span');
      n.textContent = called(c);
      b.append(g, n);
      li.append(b, button('pen i', I.pen, 'Rename', () => { draw.naming = c.label; draw(); }));
      return li;
    }));
  }
  $('flash').classList.toggle('gone', !caps.torch);
  $('flash').classList.toggle('on', torch);
  $('flip').classList.toggle('gone', !cams.some(c => c.kind === 'front') || cams.length < 2);
  $('hide').classList.toggle('on', !!now.hide);
  $('rec').classList.toggle('on', !!now.rec);
  const e = caps.exposureCompensation;
  $('exposurerow').hidden = !e;
  if (e) {
    Object.assign($('exposure'), { min: e.min, max: e.max, step: e.step || 0.1 });
    if (document.activeElement !== $('exposure')) $('exposure').value = exposure;
    $('exposurerow').children[1].textContent = (exposure > 0 ? '+' : '') + (+exposure).toFixed(1);
  }
  for (const [box, v] of [['lines-pick', want.lines], ['fps-pick', want.fps]]) for (const b of $(box).children) b.classList.toggle('on', +b.value === v);
  $('mirror').classList.toggle('on', keep.get('mirror', true));
  $('grid').classList.toggle('on', keep.get('grid', false));
  $('lines').hidden = !keep.get('grid', false);
}
function dark(on) {
  $('black').hidden = !on;
}
function sheet(on) {
  $('sheet').classList.toggle('open', on);
  $('sheet').setAttribute('aria-hidden', !on);
  $('shade').hidden = !on;
  if (!on) document.activeElement?.blur();
}
let last = 0;
setInterval(async () => {
  if (!link?.up || document.hidden) return;
  const s = await link.stats().catch(() => ({}));
  const rate = s.bytes > last ? (s.bytes - last) * 8 / 2e6 : 0;
  last = s.bytes || 0;
  $('stats').textContent = s.w ? `${s.w} × ${s.h}   ${Math.round(s.fps || 0)} fps   ${rate.toFixed(1)} Mbit` : '';
}, 2000);
setInterval(state, 60000);

// ------------------------------------------------------------ hands

for (const [k, g] of [['dark', I.moon], ['more', I.gear], ['flash', I.flash], ['hide', I.hide], ['flip', I.flip]]) $(k).textContent = g;
$('dark').onclick = () => { dark(true); say('Tap to wake the screen'); };
$('black').onclick = () => dark(false);
$('more').onclick = () => sheet(true);
$('shade').onclick = () => sheet(false);
$('flash').onclick = () => setTorch(!torch);
$('flip').onclick = turn;
$('shot').onclick = () => { link?.say({ act: 'photo' }); $('stage').animate?.([{ opacity: .2 }, { opacity: 1 }], 220); };
$('rec').onclick = () => link?.say({ act: 'record' });
$('hide').onclick = () => link?.say({ act: 'hide' });
$('exposure').oninput = e => setExposure(+e.target.value);
$('mirror').onclick = () => { keep.set('mirror', !keep.get('mirror', true)); draw(); };
$('grid').onclick = () => { keep.set('grid', !keep.get('grid', false)); draw(); };
$('lines-pick').onclick = e => { if (e.target.value) { want.lines = +e.target.value; link?.say({ quality: [want.lines, want.fps] }); size().then(tune); draw(); } };
$('fps-pick').onclick = e => { if (e.target.value) { want.fps = +e.target.value; link?.say({ quality: [want.lines, want.fps] }); size().then(tune); draw(); } };
$('forget').onclick = () => {
  gone = true;
  link?.end();
  sheet(false);
  stream?.getTracks().forEach(t => t.stop());
  track = null;
  hello('Disconnected', 'Connect', () => { gone = false; begin(); });
};
// the sheet goes down with the finger
let grip = null;
$('sheet').addEventListener('touchstart', e => grip = $('sheet').scrollTop <= 0 && e.target.type !== 'range' ? e.touches[0].clientY : null, { passive: true });
$('sheet').addEventListener('touchmove', e => {
  if (grip === null) return;
  const d = e.touches[0].clientY - grip;
  if (d > 0) $('sheet').style.transform = `translateY(${d}px)`;
}, { passive: true });
$('sheet').addEventListener('touchend', e => {
  if (grip !== null && e.changedTouches[0].clientY - grip > 90) sheet(false);
  $('sheet').style.transform = '';
  grip = null;
});

const fingers = new Map();
let pinch = null, crop = 1;
const stage = $('stage');
const spread = () => { const [a, b] = [...fingers.values()]; return Math.hypot(a.x - b.x, a.y - b.y); };
stage.addEventListener('pointerdown', e => {
  awake();
  fingers.set(e.pointerId, { x: e.clientX, y: e.clientY, at: Date.now(), sx: e.clientX, sy: e.clientY });
  if (fingers.size === 2) pinch = { d: spread(), z: caps.zoom ? zoom : crop };
});
stage.addEventListener('pointermove', e => {
  const f = fingers.get(e.pointerId);
  if (!f) return;
  f.x = e.clientX;
  f.y = e.clientY;
  if (!pinch || fingers.size < 2) return;
  const z = pinch.z * spread() / pinch.d;
  if (caps.zoom) setZoom(z);
  else link?.say({ crop: crop = Math.min(8, Math.max(1, z)) });
  $('factor').textContent = (caps.zoom ? zoom : crop).toFixed(1) + '×';
  $('factor').hidden = false;
  clearTimeout(stage.t);
  stage.t = setTimeout(() => $('factor').hidden = true, 900);
});
let tapped = 0;
const lift = e => {
  const f = fingers.get(e.pointerId);
  fingers.delete(e.pointerId);
  if (pinch) {
    if (!fingers.size) pinch = null;
    return;
  }
  if (!f || e.type !== 'pointerup' || Date.now() - f.at > 350 || Math.hypot(e.clientX - f.sx, e.clientY - f.sy) > 12) return;
  // twice turns the phone's camera round
  if (Date.now() - tapped < 300) { tapped = 0; turn(); } else { tapped = Date.now(); focus(e.clientX, e.clientY); }
};
stage.addEventListener('pointerup', lift);
stage.addEventListener('pointercancel', lift);
document.addEventListener('gesturestart', e => e.preventDefault());

begin();
