// Interactive menu demo built from the game's own UI assets (images/ISSHIKI, sfx, music, video).
// Menu labels come from ISSHIKI/TITLE/TITLE.SEQ and SELECT/SELECT.SEQ, announcer voices from the
// SEL sound bank. Sprite placement is reconstructed (the menu scripts that position sprites are
// only partly decoded), so layouts are close to, not identical with, the original screens.
//
// Keys: arrows move, Enter / Space / Z confirm, Esc / Backspace / X back, 1-3 costume, R random.

const IMG = 'images/ISSHIKI/';
const W = 640, H = 480;

// ------------------------------------------------------------------ data
// Internal order shared by the 256x256 portraits (CHRSEL 13.., VERSUS 7..)
const CHARS = [
  { code: 'YUG', name: 'YUGO', beast: 'THE WOLF', plate: [10, 0, 0], voice: 3 },
  { code: 'ALI', name: 'ALICE', beast: 'THE RABBIT', plate: [10, 0, 1], voice: 4 },
  { code: 'LON', name: 'LONG', beast: 'THE TIGER', plate: [10, 0, 2], voice: 5 },
  { code: 'MAR', name: 'SHINA', beast: 'THE LEOPARD', plate: [11, 0, 1], voice: 7 },
  { code: 'SHU', name: 'XION', beast: 'THE UNBORN', plate: [11, 1, 1], voice: 14 },
  { code: 'BUS', name: 'BUSUZIMA', beast: 'THE CHAMELEON', plate: [10, 1, 0], voice: 8 },
  { code: 'JEN', name: 'JENNY', beast: 'THE BAT', plate: [10, 1, 1], voice: 10 },
  { code: 'BAK', name: 'BAKURYU', beast: 'THE MOLE', plate: [11, 0, 0], voice: 9 },
  { code: 'ULI', name: 'URIKO', beast: 'THE HALF BEAST', plate: [10, 0, 3], voice: 6 },
  { code: 'GAD', name: 'GADO', beast: 'THE LION', plate: [10, 1, 3], voice: 12 },
  { code: 'STU', name: 'STUN', beast: 'THE INSECT', plate: [10, 1, 2], voice: 11 },
  { code: 'RON', name: 'SHENLONG', beast: 'THE TIGER', plate: [11, 1, 0], voice: 13 },
  { code: 'MBA', name: 'KOHRYU', beast: 'THE IRON MOLE', plate: [11, 1, 2], voice: null },
  { code: 'URA', name: 'URANUS', beast: 'THE CHIMERA', plate: [11, 0, 3], voice: null },
];
const STAGES = [
  'DINO MUSEUM', 'UNDER GROUND FALLS', 'FREEZING SPACE', 'SEA FORTRESS', 'MIDNIGHT CITY',
  'SILENT TEMPLE', 'SLUM STREET', 'MYSTERY RELICS', 'BEAST LEGACY',
];
const MAIN = ['ARCADE', 'VS BATTLE', 'SURVIVAL', 'PRACTICE', 'OPTIONS'];
const OPTIONS = ['CPU BATTLE MODE', 'GAME SETTINGS', 'CONTROLLER CONFIG.', 'SOUND OPTIONS', 'PLAY DATA', 'PICTURES', 'SAVE OPTIONS', 'EXTRA MODES', 'EXIT'];
const ONOFF = ['ON', 'OFF'];
const range = (a, b) => Array.from({ length: b - a + 1 }, (_, i) => String(a + i));
const SE_TYPES = [
  ['COMMON', 'sfx/CMN/CMN00'], ['GAME', 'sfx/CMN/GAME'], ['SELECT', 'sfx/CMN/SEL'],
  ...STAGES.map((_, i) => [`STAGE${i + 1}`, `sfx/STG/STG0${i + 1}`]),
  ...['ALI', 'BAK', 'BUS', 'GAD', 'JEN', 'LON', 'MAR', 'RON', 'YUG', 'SHU', 'STU', 'ULI', 'MBA', 'URA']
    .map(c => [CHARS.find(x => x.code === c).name, `sfx/CHR/${c}00`]),
];
const BGM = ['01', '02', '03', '04', '05', '06', '07', '08', '09', '10', '11', '12', '13', '14', '15', '16', '17', '22'];
const ENDINGS = ['ALI', 'BAK', 'BUS', 'GAD', 'JEN', 'LON', 'MAR', 'RON', 'STU', 'ULI', 'SHU', 'YUG'];

// ------------------------------------------------------------------ bitmap fonts
const FONTS = {
  // CHRSEL/0: ASCII 0x20-0x7F, 16 x 6 cells of 24x24
  small: { url: IMG + 'CHRSEL/0.png', cw: 24, ch: 24, cols: 16, map: c => c.charCodeAt(0) - 32, space: 10 },
  // MESSAGE/0: 0-9 A-Z ! ?, 10 per row, 64x48 cells
  big: { url: IMG + 'MESSAGE/0.png', cw: 64, ch: 48, cols: 10, map: c => '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ!?'.indexOf(c), space: 22 },
};
async function loadFont(f) {
  const img = new Image();
  img.src = f.url;
  await img.decode();
  const cv = document.createElement('canvas');
  cv.width = img.width; cv.height = img.height;
  const cx = cv.getContext('2d');
  cx.drawImage(img, 0, 0);
  const d = cx.getImageData(0, 0, img.width, img.height).data;
  f.w = img.width; f.h = img.height; f.ink = [];
  const cells = f.cols * Math.floor(img.height / f.ch);
  for (let i = 0; i < cells; i++) {
    const x0 = (i % f.cols) * f.cw, y0 = Math.floor(i / f.cols) * f.ch;
    let lo = f.cw, hi = -1;
    for (let x = 0; x < f.cw; x++) for (let y = 0; y < f.ch; y++) {
      if (d[((y0 + y) * img.width + x0 + x) * 4 + 3] > 40) { lo = Math.min(lo, x); hi = Math.max(hi, x); break; }
    }
    f.ink.push(hi < 0 ? null : [lo, hi - lo + 1]);
  }
}
/** Text element in a bitmap font. opts: x, y, s (scale), align ('left'|'center'|'right'), cls */
function text(str, font, o = {}) {
  const f = FONTS[font], s = o.s || 1;
  const el = document.createElement('div');
  el.className = 'dm-text ' + (o.cls || '');
  let wsum = 0;
  for (const c of font === 'big' ? String(str).toUpperCase() : String(str)) {
    const i = f.map(c);
    const ink = i >= 0 ? f.ink[i] : null;
    if (!ink) { const sp = document.createElement('span'); sp.style.width = f.space * s + 'px'; el.append(sp); wsum += f.space * s; continue; }
    const g = document.createElement('span');
    const gx = (i % f.cols) * f.cw + ink[0], gy = Math.floor(i / f.cols) * f.ch;
    Object.assign(g.style, {
      width: ink[1] * s + 'px', height: f.ch * s + 'px', backgroundImage: `url("${f.url}")`,
      backgroundSize: `${f.w * s}px ${f.h * s}px`, backgroundPosition: `${-gx * s}px ${-gy * s}px`,
      marginRight: (font === 'big' ? 1 : 2) * s + 'px',
    });
    el.append(g);
    wsum += (ink[1] + (font === 'big' ? 1 : 2)) * s;
  }
  el.style.height = f.ch * s + 'px';
  const x = o.x ?? W / 2;
  el.style.left = (o.align === 'left' ? x : o.align === 'right' ? x - wsum : x - wsum / 2) + 'px';
  el.style.top = (o.y ?? 0) + 'px';
  return el;
}

// ------------------------------------------------------------------ sound
const snd = { on: true, bgmVol: 0.8, seVol: 0.9, bgm: null };
function sfx(path, vol = 1) {
  if (!snd.on) return;
  try { const a = new Audio(path); a.volume = Math.min(1, vol * snd.seVol); a.play().catch(() => {}); } catch {}
}
const beep = () => sfx('sfx/CMN/CMN00/006.wav', 0.7);
const okSnd = () => sfx('sfx/CMN/CMN00/007.wav', 0.9);
const voice = n => n != null && sfx(`sfx/CMN/SEL/${String(n).padStart(3, '0')}.wav`);
/* Menu music, as the game's scripts request it (SEQ op 0x14 sub 0 = play BGM id; ids resolved
   by SLUS_202.12 0x1c4cd4 / 0x1c49d4):
     TITLE.SEQ   op14.00 #0x0a  -> id 10 = STR\M11.PCM streamed     (title, main menu, options)
     SELECT.SEQ  op14.08 #0x101,#2 loads SE bank CMN\M12 into slot 2, then op14.00 #0x0b
                               -> id 11 = slot 2 programs 0/1 (L/R), a looping SPU sample
                                  (character select, stage select, VS screen)
     stage N (helper 0x1c4924) -> id N = M(N+1)                    (fight)
   The bank loop is rebuilt from the two exported mono channels with its SPU loop point. */
const MUSIC = {
  M11: { stream: 'music/M11.ogg' },
  M12: { left: 'sfx/CMN/M12/000.wav', right: 'sfx/CMN/M12/001.wav', loopStart: 13468 / 16000 },
};
let actx = null, gain = null;
const bankCache = new Map();
async function bankBuffer(m) {
  if (bankCache.has(m.left)) return bankCache.get(m.left);
  const p = (async () => {
    const dec = async u => actx.decodeAudioData(await (await fetch(u)).arrayBuffer());
    const [l, r] = await Promise.all([dec(m.left), dec(m.right)]);
    const n = Math.min(l.length, r.length);
    const b = actx.createBuffer(2, n, l.sampleRate);
    b.copyToChannel(l.getChannelData(0).subarray(0, n), 0);
    b.copyToChannel(r.getChannelData(0).subarray(0, n), 1);
    return b;
  })();
  bankCache.set(m.left, p);
  return p;
}
let musicKey = null, musicNode = null, musicToken = 0;
function stopBgm() {
  musicToken++;
  musicKey = null;
  if (musicNode) { try { musicNode.pause ? musicNode.pause() : musicNode.stop(); } catch {} musicNode = null; }
}
/** Play a track key from MUSIC, or a BGM file number ('01'..'22'); keeps playing if already on. */
async function music(key) {
  if (key === musicKey) return;
  stopBgm();
  if (!key || !snd.on) return;
  musicKey = key;
  const tok = musicToken;
  const m = MUSIC[key] || { stream: `music/M${key}.ogg` };
  if (m.stream) {
    const a = new Audio(m.stream);
    a.loop = true; a.volume = snd.bgmVol;
    musicNode = a;
    a.play().catch(() => { if (musicNode === a) musicKey = null; });
    return;
  }
  try {
    actx ||= new (window.AudioContext || window.webkitAudioContext)();
    if (!gain) { gain = actx.createGain(); gain.connect(actx.destination); }
    gain.gain.value = snd.bgmVol;
    if (actx.state === 'suspended') await actx.resume();
    const buf = await bankBuffer(m);
    if (tok !== musicToken) return;
    const src = actx.createBufferSource();
    src.buffer = buf; src.loop = true; src.loopStart = m.loopStart; src.loopEnd = buf.duration;
    src.connect(gain); src.start();
    musicNode = src;
  } catch (e) { console.warn('music', e); musicKey = null; }
}
function setMusicVolume(v) {
  snd.bgmVol = v;
  if (musicNode && musicNode.volume != null) musicNode.volume = v;
  if (gain) gain.gain.value = v;
}
const playBgm = id => music(id);
const SCREEN_MUSIC = {
  title: 'M11', menu: 'M11', options: 'M11', gamesettings: 'M11', sound: 'M11', extra: 'M11',
  playdata: 'M11', save: 'M11', pictures: 'M11', chrsel: 'M12', stgsel: 'M12', versus: 'M12',
};

// ------------------------------------------------------------------ scaffolding
const $ = id => document.getElementById(id);
let root, stage, timers = [], keyHandler = null, current = null;
const st = { mode: 'ARCADE', p: [null, null], costume: [0, 0], stage: 0, cursor: [0, 0], picking: 0 };

function el(tag, cls, style = {}, parent) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  Object.assign(e.style, style);
  (parent || stage).append(e);
  return e;
}
function img(src, x, y, w, h, extra = {}, parent) {
  return el('div', 'dm-img ' + (extra.cls || ''), {
    left: x + 'px', top: y + 'px', width: w + 'px', height: h + 'px',
    backgroundImage: `url("${IMG}${src}.png")`, ...(extra.style || {}),
  }, parent);
}
function bg(src) { return img(src, 0, 0, W, H, { style: { backgroundSize: '100% 100%' } }); }
function later(ms, f) { timers.push(setTimeout(f, ms)); }
function clear() {
  endingRun++;
  for (const t of timers) clearTimeout(t);
  timers = [];
  stage.innerHTML = '';
  keyHandler = null;
}
function hint(str) { stage.append(text(str, 'small', { y: H - 24, s: 0.5, cls: 'dm-hint' })); }

// ------------------------------------------------------------------ screens
const SCREENS = {};
const NAV = [
  ['boot', 'Boot movies'], ['title', 'Title'], ['menu', 'Main menu'], ['chrsel', 'Character select'],
  ['stgsel', 'Stage select'], ['versus', 'VS screen'], ['fight', 'Loading / Fight'],
  ['options', 'Options'], ['sound', 'Sound test'], ['pictures', 'Pictures'],
];
function go(name, push = true) {
  if (!SCREENS[name]) name = 'title';
  clear();
  current = name;
  for (const b of root.querySelectorAll('[data-dm]')) b.classList.toggle('on', b.dataset.dm === name);
  // the fight screen's loading stops the select music; the stage BGM starts at GET READY
  if (name in SCREEN_MUSIC) music(SCREEN_MUSIC[name]); else stopBgm();
  SCREENS[name]();
  const h = new URLSearchParams(location.hash.slice(1));
  if (h.get('demo') !== name) {
    const url = '#demo=' + name;
    if (push) history.pushState({ demo: name }, '', url); else history.replaceState({ demo: name }, '', url);
  }
}
const pickRandom = arr => arr[Math.floor(Math.random() * arr.length)];
function ensurePlayers() {
  if (st.p[0] == null) st.p[0] = 0;
  if (st.p[1] == null) st.p[1] = 1;
}

// Boot as in the USA release (main loop states 1-2, SLUS_202.12 0x1bade0): ACT.PSS (Activision),
// HUDSONCI.PSS (Hudson), BR.PSS (opening movie), then the title. The NAMCO/Eighting logo images
// on the disc are not shown by this version.
SCREENS.boot = () => {
  const seq = ['ACT', 'HUDSONCI', 'BR'];
  let i = 0;
  const v = el('video', 'dm-video', {});
  v.playsInline = true;
  const next = () => {
    if (i >= seq.length) return go('title', false);
    v.src = `video/${seq[i++]}.mp4`;
    v.muted = !snd.on;
    v.play().catch(() => { v.muted = true; v.play().catch(() => {}); });
  };
  v.onended = next;
  next();
  keyHandler = k => { if (k === 'ok') next(); if (k === 'back') go('title', false); };
  hint('ENTER: NEXT MOVIE   ESC: SKIP TO TITLE');
};

function titleBackdrop(dim) {
  bg('TITLE/1');
  img('TITLE/0', 0, 0, W, H, { style: { backgroundSize: '100% 100%', opacity: 0.55 }, cls: 'dm-pulse' });
  // beast crests (one per fighter) cycling faintly behind the logo
  const crest = img('TITLE/13', 192, 96, 256, 256, { style: { opacity: 0.18 }, cls: 'dm-crest' });
  let ci = 0;
  const cycle = () => { ci = (ci + 1) % 14; crest.style.backgroundImage = `url("${IMG}TITLE/${13 + ci}.png")`; later(1500, cycle); };
  later(1500, cycle);
  img('TITLE/4', 64, 112, 512, 256, { style: { opacity: 0.5 }, cls: 'dm-spin' });
  img('TITLE/5', 64, 112, 512, 256, { style: { opacity: 0.6 }, cls: 'dm-spin2' });
  if (dim) el('div', 'dm-black', { inset: 0, opacity: 0.35 });
}

SCREENS.title = () => {
  titleBackdrop(false);
  img('TITLE/6', 0, 70, 640, 256, { cls: 'dm-zoomin' });
  stage.append(text('PRESS START BUTTON', 'small', { y: 350, s: 0.9, cls: 'dm-blink' }));
  img('TITLE/9', 256, 392, 128, 128, { style: { transform: 'scale(.55)', transformOrigin: 'top center' } });
  keyHandler = k => { if (k === 'ok') { voice(2); go('menu'); } if (k === 'back') go('boot'); };
};

SCREENS.menu = () => {
  titleBackdrop(true);
  img('TITLE/6', 120, 10, 640, 256, { style: { transform: 'scale(.62)', transformOrigin: 'top left' } });
  let sel = Math.max(0, MAIN.indexOf(st.mode));
  const items = MAIN.map((m, i) => {
    const t = text(m, 'big', { y: 190 + i * 52, s: 0.72, cls: 'dm-item' });
    t.onclick = () => { sel = i; draw(); choose(); };
    t.onmouseenter = () => { if (sel !== i) { sel = i; beep(); draw(); } };
    stage.append(t);
    return t;
  });
  const draw = () => items.forEach((t, i) => t.classList.toggle('sel', i === sel));
  const choose = () => {
    okSnd();
    const m = MAIN[sel];
    if (m === 'OPTIONS') return go('options');
    st.mode = m; st.p = [null, null]; st.picking = 0;
    go('chrsel');
  };
  draw();
  hint('UP/DOWN: SELECT   ENTER: DECIDE   ESC: BACK');
  keyHandler = k => {
    if (k === 'up' || k === 'down') { sel = (sel + (k === 'up' ? MAIN.length - 1 : 1)) % MAIN.length; beep(); draw(); }
    if (k === 'ok') choose();
    if (k === 'back') go('title');
  };
};

SCREENS.chrsel = () => {
  bg('CHRSEL/5');
  img('CHRSEL/4', 0, 0, W, H, { style: { backgroundSize: '100% 100%', opacity: 0.6 }, cls: 'dm-pulse' });
  const vsCom = st.mode !== 'VS BATTLE';
  stage.append(text(st.mode, 'big', { y: 8, s: 0.5 }));
  // big portraits + name plates
  const side = i => {
    const box = el('div', 'dm-side' + (i ? ' right' : ''), { left: (i ? 400 : 16) + 'px', top: '34px' });
    const por = img('CHRSEL/13', 8, 0, 208, 208, {}, box);
    if (i) por.style.transform = 'scaleX(-1)';
    const plate = el('div', 'dm-plate', { left: 0, top: '196px' }, box);
    const cos = el('div', '', { position: 'absolute', left: 0, top: '258px', width: '224px', height: '16px' }, box);
    const tag = el('div', 'dm-tag ' + (i ? (vsCom ? 'com' : 'p2') : 'p1'), {}, box);
    tag.textContent = i ? (vsCom ? 'COM' : '2P') : '1P';
    return { box, por, plate, cos };
  };
  const sides = [side(0), side(1)];
  // roster: two slanted rows of seven, internal character order
  const tiles = CHARS.map((c, i) => {
    const r = Math.floor(i / 7), col = i % 7;
    const t = el('div', 'dm-tile' + (vsCom ? '' : ' vs'), { left: 58 + col * 74 + r * 18 + 'px', top: 318 + r * 60 + 'px' });
    t.style.backgroundImage = `url("${IMG}CHRSEL/${13 + i}.png")`;
    t.onclick = () => { st.cursor[st.picking] = i; refresh(); decide(); };
    t.onmouseenter = () => { if (st.cursor[st.picking] !== i) { st.cursor[st.picking] = i; beep(); refresh(); } };
    return t;
  });
  const refresh = () => {
    tiles.forEach((t, i) => {
      t.classList.toggle('c1', st.cursor[0] === i && (st.picking === 0 || st.p[0] === i));
      t.classList.toggle('c2', st.picking === 1 && st.cursor[1] === i);
    });
    for (const i of [0, 1]) {
      const ci = st.p[i] ?? (i === st.picking ? st.cursor[i] : null);
      const s = sides[i];
      s.box.style.visibility = ci == null ? 'hidden' : 'visible';
      if (ci == null) continue;
      const c = CHARS[ci];
      s.por.style.backgroundImage = `url("${IMG}CHRSEL/${13 + ci}.png")`;
      s.box.classList.toggle('locked', st.p[i] != null);
      const [im, col, row] = c.plate;
      Object.assign(s.plate.style, { backgroundImage: `url("${IMG}CHRSEL/${im}.png")`, backgroundPosition: `${-col * 224}px ${-row * 64}px` });
      s.cos.innerHTML = '';
      s.cos.append(text(`COSTUME ${st.costume[i] + 1}`, 'small', { x: 112, y: 0, s: 0.6 }));
    }
  };
  const decide = () => {
    const i = st.picking;
    st.p[i] = st.cursor[i];
    voice(CHARS[st.p[i]].voice); okSnd();
    if (i === 0) {
      st.picking = 1;
      if (vsCom) {
        // the CPU opponent rolls through the roster before settling
        let n = 0, target = (st.p[0] + 1 + Math.floor(Math.random() * (CHARS.length - 1))) % CHARS.length;
        const roll = () => {
          st.cursor[1] = (st.cursor[1] + 1) % CHARS.length; beep(); refresh();
          if (++n < 14 || st.cursor[1] !== target) later(70, roll);
          else { st.p[1] = target; st.costume[1] = Math.floor(Math.random() * 3); refresh(); voice(CHARS[target].voice); later(1200, next); }
        };
        st.cursor[1] = 0; roll();
      } else { st.cursor[1] = st.cursor[1] || 1; refresh(); }
    } else later(1000, next);
    refresh();
  };
  const next = () => go(st.mode === 'ARCADE' || st.mode === 'SURVIVAL' ? 'versus' : 'stgsel');
  refresh();
  hint('ARROWS: MOVE  1-3: COSTUME  R: RANDOM CHARACTER  ESC: BACK');
  keyHandler = k => {
    const i = st.picking;
    if (st.p[i] != null) return;
    const c = st.cursor[i];
    if (k === 'left') st.cursor[i] = (c + CHARS.length - 1) % CHARS.length;
    if (k === 'right') st.cursor[i] = (c + 1) % CHARS.length;
    if (k === 'up' || k === 'down') st.cursor[i] = (c + 7) % CHARS.length;
    if (['left', 'right', 'up', 'down'].includes(k)) { beep(); refresh(); }
    if (/^[123]$/.test(k)) { st.costume[i] = +k - 1; beep(); refresh(); }
    if (k === 'r') { st.cursor[i] = Math.floor(Math.random() * CHARS.length); refresh(); decide(); }
    if (k === 'ok') decide();
    if (k === 'back') {
      if (i === 1 && !vsCom) { st.picking = 0; st.p[0] = null; refresh(); }
      else go('menu');
    }
  };
};

SCREENS.stgsel = () => {
  ensurePlayers();
  bg('STGSEL/3');
  const pic = img('STGSEL/4', 96, 64, 448, 269, { style: { backgroundSize: '100% 100%' } });
  img('STGSEL/1', 0, 0, W, H, { style: { backgroundSize: '100% 100%' } });
  stage.append(text('STAGE SELECT', 'big', { y: 8, s: 0.5 }));
  const la = img('STGSEL/2', 24, 166, 64, 64, { cls: 'dm-arrow' });
  const ra = img('STGSEL/2', 552, 166, 64, 64, { cls: 'dm-arrow', style: { transform: 'scaleX(-1)' } });
  la.onclick = () => move(-1); ra.onclick = () => move(1);
  let nameEl = null;
  const n = STAGES.length + 1; // + RANDOM
  let sel = Math.min(st.stage, n - 1);
  const draw = () => {
    pic.style.backgroundImage = `url("${IMG}STGSEL/${sel < STAGES.length ? 4 + sel : 13}.png")`;
    nameEl?.remove();
    nameEl = text(`-${sel < STAGES.length ? STAGES[sel] : 'RANDOM'}-`, 'small', { y: 400, s: 0.9 });
    stage.append(nameEl);
  };
  const move = d => { sel = (sel + d + n) % n; beep(); draw(); };
  pic.onclick = () => keyHandler('ok');
  draw();
  hint('LEFT/RIGHT: SELECT   ENTER: DECIDE   ESC: BACK');
  keyHandler = k => {
    if (k === 'left' || k === 'up') move(-1);
    if (k === 'right' || k === 'down') move(1);
    if (k === 'ok') { okSnd(); st.stage = sel < STAGES.length ? sel : Math.floor(Math.random() * STAGES.length); go('versus'); }
    if (k === 'back') { st.p[1] = null; st.picking = 1; go('chrsel'); }
  };
};

SCREENS.versus = () => {
  ensurePlayers();
  if (st.mode === 'ARCADE' || st.mode === 'SURVIVAL') st.stage = st.stage ?? 0;
  bg('VERSUS/25');
  img('VERSUS/5', 0, 0, W, H, { style: { backgroundSize: '100% 100%', mixBlendMode: 'screen', opacity: 0.5 }, cls: 'dm-streak' });
  const p = st.p;
  img(`VERSUS/${7 + p[0]}`, -10, 60, 320, 320, { style: { backgroundSize: '100% 100%' }, cls: 'dm-inl' });
  img(`VERSUS/${7 + p[1]}`, 330, 60, 320, 320, { style: { backgroundSize: '100% 100%', transform: 'scaleX(-1)' }, cls: 'dm-inr' });
  for (const i of [0, 1]) {
    const [im, col, row] = CHARS[p[i]].plate;
    el('div', 'dm-plate dm-fade', {
      left: (i ? 400 : 16) + 'px', top: '372px', backgroundImage: `url("${IMG}VERSUS/${im + 11}.png")`,
      backgroundPosition: `${-col * 224}px ${-row * 64}px`,
    });
  }
  img('VERSUS/6', 192, 112, 256, 256, { style: { mixBlendMode: 'screen' }, cls: 'dm-flash' });
  img('VERSUS/0', 256, 176, 128, 128, { cls: 'dm-vs' });
  stage.append(text(`-${STAGES[st.stage]}-`, 'small', { y: 446, s: 0.7 }));
  later(4200, () => go('fight', false));
  keyHandler = k => { if (k === 'ok') go('fight', false); if (k === 'back') go('menu'); };
};

SCREENS.fight = () => {
  ensurePlayers();
  el('div', 'dm-black', { inset: 0 });
  img('LOADING/0', 0, 224, 640, 256, { cls: 'dm-fade' });
  later(1400, () => {
    stage.innerHTML = '';
    img(`STGSEL/${4 + st.stage}`, -40, -24, 720, 528, { style: { backgroundSize: '100% 100%', filter: 'brightness(.7)' } });
    music(String(st.stage + 2).padStart(2, '0')); // stage N -> BGM id N -> M(N+1)
    const gr = img('MESSAGE/3', 64, 176, 512, 128, { cls: 'dm-zoomin' });
    later(1500, () => { gr.remove(); img('MESSAGE/1', 96, 144, 448, 192, { cls: 'dm-zoomin' }); });
    later(3000, () => {
      const box = el('div', 'dm-links');
      const link = (label, file) => {
        const b = document.createElement('button'); b.textContent = label;
        b.onclick = () => openAsset(file); box.append(b);
      };
      const s = String(st.stage + 1).padStart(3, '0');
      link(`Stage ${STAGES[st.stage]} in 3D`, `models/STG/${s}/stage.glb`);
      for (const i of [0, 1]) link(`${CHARS[st.p[i]].name} in 3D`, `models/CHR/${CHARS[st.p[i]].code}/0${st.costume[i]}00.glb`);
      const m = document.createElement('button'); m.textContent = 'Main menu'; m.onclick = () => go('menu'); box.append(m);
    });
  });
  keyHandler = k => { if (k === 'back' || k === 'ok') go('menu'); };
};

// generic list screen (options sub-menus): rows [label, values?, action?]
function listScreen(title, rows, back, opts = {}) {
  titleBackdrop(true);
  el('div', 'dm-panel', {});
  stage.append(text(title, 'big', { y: 26, s: 0.55 }));
  let sel = 0;
  const lines = rows.map((r, i) => {
    const y = 96 + i * (opts.gap || 30);
    const t = text(r.label, 'small', { x: 90, y, s: 0.75, align: 'left', cls: 'dm-item' + (r.off ? ' off' : '') });
    t.onclick = () => { sel = i; draw(); act('ok'); };
    t.onmouseenter = () => { if (sel !== i) { sel = i; beep(); draw(); } };
    stage.append(t);
    let v = null;
    const showVal = () => {
      v?.remove();
      if (!r.values) return;
      v = text(`< ${r.values[r.vi ?? 0]} >`, 'small', { x: 560, y, s: 0.75, align: 'right', cls: 'dm-val' });
      v.onclick = () => { sel = i; draw(); act('right'); };
      stage.append(v);
    };
    showVal();
    return { t, r, showVal };
  });
  const draw = () => lines.forEach((l, i) => l.t.classList.toggle('sel', i === sel));
  const act = k => {
    const l = lines[sel], r = l.r;
    if ((k === 'left' || k === 'right') && r.values) {
      r.vi = ((r.vi ?? 0) + (k === 'left' ? r.values.length - 1 : 1)) % r.values.length;
      beep(); l.showVal(); r.change?.(r.values[r.vi]);
    }
    if (k === 'ok') { if (r.off) return; okSnd(); r.action?.(r.vi ?? 0); }
  };
  draw();
  hint(opts.hint || 'UP/DOWN: SELECT   LEFT/RIGHT: CHANGE   ENTER: DECIDE   ESC: BACK');
  keyHandler = k => {
    if (k === 'up' || k === 'down') { sel = (sel + (k === 'up' ? rows.length - 1 : 1)) % rows.length; beep(); draw(); }
    else if (k === 'back') go(back);
    else act(k);
  };
}
const settings = {
  time: { label: 'TIME LIMIT', values: ['20sec.', '40sec.', '60sec.', '90sec.', '------'], vi: 2 },
};

SCREENS.options = () => listScreen('OPTIONS', OPTIONS.map(o => ({
  label: o,
  action: () => go({ 'GAME SETTINGS': 'gamesettings', 'SOUND OPTIONS': 'sound', 'PICTURES': 'pictures', 'EXTRA MODES': 'extra', 'PLAY DATA': 'playdata', 'SAVE OPTIONS': 'save', 'EXIT': 'menu' }[o] || 'options'),
  off: ['CPU BATTLE MODE', 'CONTROLLER CONFIG.'].includes(o),
})), 'menu');

SCREENS.gamesettings = () => listScreen('GAME SETTINGS', [
  { label: 'DIFFICULTY', values: range(1, 8), vi: 3 },
  { label: 'ATTACK LEVEL', values: range(1, 5), vi: 2 },
  settings.time,
  { label: 'MATCH POINT', values: range(1, 5), vi: 1 },
  { label: 'VIBRATION', values: ONOFF },
  { label: 'WALL DISPLAY', values: ONOFF },
  { label: 'BLOOD', values: ONOFF },
  { label: 'STORY', values: ONOFF },
  { label: 'DEFAULT', action: () => { settings.time.vi = 2; go('gamesettings', false); } },
  { label: 'EXIT', action: () => go('options') },
], 'options');

const seType = { label: 'SE TYPE', values: SE_TYPES.map(s => s[0]), vi: 0 };
const seNo = { label: 'SE PLAYER', values: range(0, 99).map(n => 'NO.' + n.padStart(2, '0')), vi: 0 };
const bgmNo = { label: 'BGM PLAYER', values: BGM.map(n => 'NO.' + n), vi: 0 };
SCREENS.sound = () => listScreen('SOUND OPTIONS', [
  { label: 'OUTPUT SELECT', values: ['STEREO', 'MONO'] },
  { label: 'BGM VOLUME', values: range(0, 10), vi: Math.round(snd.bgmVol * 10), change: v => setMusicVolume(v / 10) },
  { label: 'SE VOLUME', values: range(0, 10), vi: Math.round(snd.seVol * 10), change: v => { snd.seVol = v / 10; } },
  { ...bgmNo, action: () => { const id = BGM[bgmNo.vi ?? 0]; if (musicKey === id) stopBgm(); else playBgm(id); } },
  seType,
  { ...seNo, action: () => sfx(`${SE_TYPES[seType.vi ?? 0][1]}/${String(seNo.vi ?? 0).padStart(3, '0')}.wav`) },
  { label: 'STOP MUSIC', action: stopBgm },
  { label: 'EXIT', action: () => go('options') },
], 'options', { hint: 'LEFT/RIGHT: CHANGE   ENTER: PLAY / STOP   ESC: BACK' });

SCREENS.extra = () => listScreen('EXTRA MODES', [
  'SUDDEN DEATH SURVIVAL', 'NO GUARD BATTLE', 'MAX LEVEL SURVIVAL', 'KNOCK DOWN BATTLE',
  'HIGH SPEED BATTLE', 'LOW SPEED BATTLE', 'HYPER BEAST BATTLE', 'SUMO WRESTLING BATTLE',
].map(l => ({ label: l, values: ONOFF, vi: 1 })).concat([{ label: 'EXIT', action: () => go('options') }]), 'options');

SCREENS.playdata = () => listScreen('PLAY DATA', [
  'ARCADE RANKING', 'ARCADE VS RANKING', 'SURVIVAL RANKING', 'PLAY DATA', 'VS DIAGRAM',
].map(l => ({ label: l, off: true })).concat([{ label: 'EXIT', action: () => go('options') }]), 'options');

SCREENS.save = () => listScreen('SAVE OPTIONS', [
  { label: 'AUTO SAVE', values: ONOFF }, { label: 'LOAD', off: true }, { label: 'SAVE', off: true },
  { label: 'EXIT', action: () => go('options') },
], 'options');

// PICTURES: ending artwork per fighter (top 640x256 + bottom 640x128 halves) and the FMVs
SCREENS.pictures = () => listScreen('PICTURES', [
  { label: 'MOVIES', values: ['OPENING', 'ENDING', 'INTRO'], action: i => playMovie(['BR', 'END', 'ACT'][i]) },
  ...ENDINGS.map(c => ({ label: CHARS.find(x => x.code === c).name, action: () => showEnding(c) })),
  { label: 'EXIT', action: () => go('options') },
], 'options', { gap: 23, hint: 'ENTER: VIEW   LEFT/RIGHT: CHANGE MOVIE   ESC: BACK' });

// Ending player: runs the event list decoded from ENDING.SEQ (data/endings.json): BGM, 30-frame
// picture fades (alpha 0x60/0x80), dialogue blocks that wait for a button or time out, waits.
// Timing and order are the game's; the text box placement is reconstructed.
let endingsP = null;
const loadEndings = () => (endingsP ||= fetch('data/endings.json').then(r => r.json()).then(j => j.endings).catch(() => ({})));
const BGM_IDS = { 0x0a: 'M11', 0x15: '22' }; // ids used by the menu/ending scripts (0x1c4cd4)
async function showEnding(code) {
  clear();
  const run = ++endingRun;
  el('div', 'dm-black', { inset: 0 });
  const ed = (await loadEndings())[code];
  if (run !== endingRun) return;
  if (!ed) { stage.append(text('NO ENDING DATA', 'small', { y: 220, s: 0.8 })); keyHandler = () => go('pictures', false); return; }
  const dir = code === 'ALI' ? 'ARI' : code; // Alice's ending folder is EDARI
  const pics = [];
  const picture = k => {
    if (pics[k]) return pics[k];
    const box = el('div', 'dm-endpic', { left: 0, top: '0px', width: W + 'px', height: '384px', opacity: 0 });
    // the picture is stored as a 640x256 top and 640x128 bottom texture: join them in one canvas
    const cv = document.createElement('canvas');
    cv.width = 640; cv.height = 384; cv.style.cssText = 'position:absolute;left:0;top:0;width:640px;height:384px';
    box.append(cv);
    const cx = cv.getContext('2d');
    [[k * 2, 0], [k * 2 + 1, 256]].forEach(([n, y]) => {
      const im = new Image();
      im.onload = () => cx.drawImage(im, 0, y);
      im.src = `${IMG}ENDING/ED${dir}/${n}.png`;
    });
    return (pics[k] = box);
  };
  const tbox = el('div', 'dm-endtext', { left: 0, top: '384px', width: W + 'px', height: '96px', opacity: 0 });
  let skip = null; // resolves the current key wait
  const sleep = frames => new Promise(res => { const t = setTimeout(res, frames * 1000 / 60); timers.push(t); skip = () => { clearTimeout(t); res(); }; });
  const fade = (node, to, frames) => { node.style.transition = `opacity ${frames / 60}s linear`; node.style.opacity = to; };
  keyHandler = k => {
    if (k === 'ok') skip?.();
    if (k === 'back') { endingRun++; stopBgm(); go('pictures', false); }
  };
  for (const [op, a] of ed.events) {
    if (run !== endingRun) return;
    if (op === 'music') music(BGM_IDS[a] || null);
    else if (op === 'wait') await sleep(a);
    else if (op === 'in' && a >= 1) fade(picture(a - 1), 0x60 / 0x80, 30);
    else if (op === 'out' && a >= 1) fade(picture(a - 1), 0, 30);
    else if (op === 'out' && a === 0) { for (const p of pics) if (p) fade(p, 0, 30); fade(tbox, 0, 30); stopBgm(); }
    else if (op === 'clear') fade(tbox, 0, 6);
    else if (op === 'text') {
      await sleep(6);
      tbox.innerHTML = '';
      a.replace(/\n$/, '').split('\n').forEach((line, i) => {
        if (!line) return;
        const t = text(line, 'small', { x: 40, align: 'left', y: 6 + i * 21, s: 0.72, cls: line.startsWith('--') ? 'dm-speaker' : '' });
        tbox.append(t);
      });
      fade(tbox, 1, 6);
    } else if (op === 'key') await sleep(a);
  }
  if (run === endingRun) go('pictures', false);
}
let endingRun = 0;
function playMovie(name) {
  clear();
  stopBgm();
  const v = el('video', 'dm-video', {});
  v.src = `video/${name}.mp4`; v.autoplay = true; v.controls = true;
  v.onended = () => go('pictures', false);
  keyHandler = k => { if (k === 'back') go('pictures', false); };
}

// ------------------------------------------------------------------ host page integration
let fitObs = null;
function openAsset(file) {
  hide();
  location.hash = 'view=' + encodeURIComponent(file);
}
/** Current music track key (for tests / debugging). */
export const musicState = () => ({ key: musicKey, playing: !!musicNode });
export function isActive() { return document.body.classList.contains('demo-on'); }
function fit() {
  const host = $('dmHost');
  const s = Math.min(host.clientWidth / W, host.clientHeight / H);
  stage.style.transform = `translate(-50%, -50%) scale(${s})`;
}
/** Show the demo on `screen` (called by the host page for #demo=<screen> URLs). */
export async function show(screen) {
  document.body.classList.add('demo-on');
  $('tabAssets').classList.remove('on'); $('tabDemo').classList.add('on');
  if (!root) await init();
  fit();
  if (screen !== current || !stage.childElementCount) go(screen || 'boot', false);
}
export function hide() {
  if (!isActive()) return;
  clear(); stopBgm();
  document.body.classList.remove('demo-on');
  $('tabDemo').classList.remove('on'); $('tabAssets').classList.add('on');
}
async function init() {
  root = $('demo');
  root.innerHTML = `<nav class="dm-nav">${NAV.map(([k, l]) => `<button data-dm="${k}">${l}</button>`).join('')}
    <label class="dm-snd"><input type="checkbox" id="dmSound" checked> Sound</label>
    <p class="dm-note">Rebuilt from the game's menu art, labels, voices and music. Arrows / Enter / Esc, or the mouse.
    Layouts are reconstructed; the original sprite positions live in partly decoded scripts.</p></nav>
    <div class="dm-host" id="dmHost"><div class="dm-stage" id="dmStage"></div></div>`;
  stage = $('dmStage');
  root.querySelector('.dm-nav').addEventListener('click', e => {
    const b = e.target.closest('[data-dm]'); if (!b) return;
    if (['versus', 'fight', 'stgsel'].includes(b.dataset.dm)) ensurePlayers();
    go(b.dataset.dm);
  });
  $('dmSound').onchange = e => {
    snd.on = e.target.checked;
    if (!snd.on) stopBgm(); else if (current in SCREEN_MUSIC) music(SCREEN_MUSIC[current]);
  };
  await Promise.all(Object.values(FONTS).map(loadFont));
  fitObs = new ResizeObserver(fit); fitObs.observe($('dmHost'));
  const KEYS = { ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right', Enter: 'ok', ' ': 'ok', z: 'ok', Z: 'ok', Escape: 'back', Backspace: 'back', x: 'back', X: 'back', r: 'r', R: 'r', 1: '1', 2: '2', 3: '3' };
  window.addEventListener('keydown', e => {
    if (!isActive() || e.target.closest?.('input,select,textarea,video')) return;
    const k = KEYS[e.key];
    if (!k) return;
    e.preventDefault(); e.stopPropagation();
    keyHandler?.(k);
  }, true);
}
