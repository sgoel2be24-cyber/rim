// The pretend Mac. Every gesture is read by the same compiled engine the app uses.
{
const $ = id => document.getElementById(id);
const pad = $('pad'), hud = $('hud'), panel = $('panel'), screen = $('screen');
const APPS = { browser: ['Browser', 'demo.browser'], notes: ['Notes', 'demo.notes'], music: ['Music', 'demo.music'] };
const TABS = [
  ['Tide tables', 'High water at 6:12', ['The evening tide runs higher than the morning one all week. The harbour steps will be under water for about forty minutes on each side of it.', 'Boats drawing more than a metre should be out past the buoy by five. The channel silted up on its north side over the autumn, and the markers have not moved yet.', 'The ferry keeps its winter hours. The last crossing leaves at eight, and waits ten minutes if the train is late.', 'Swimmers use the west slip. The water is nine degrees, which is warmer than the air.', 'Lamps on the outer wall are lit from dusk. If one is out, tell the harbour office, and they will send someone the same night.', 'Next week the tides ease. By Thursday the steps stay dry all day.']],
  ['Trail map', 'The ridge path is open', ['Snow stops at the treeline. Above it the path is packed hard and easy to follow, though the last hundred metres want good boots.', 'Allow four hours up and three down. There is water at the second hut and nowhere after it.', 'The lower loop takes an hour and stays in the trees. It is the better walk in wind.']],
  ['Bread', 'A loaf for tomorrow', ['Mix flour, water, salt and a spoon of starter tonight. It needs no kneading, only time and a cover.', 'Fold it twice before bed. In the morning shape it, rest it for an hour, and bake it in a lidded pot.', 'Leave it alone until it is cool. This is the hard part.']],
];
const WORDS = 'Things to pack for the lake: two warm jumpers, the good torch, rope, matches, coffee, a pan, the green tent, a book each, and nothing that needs charging.'.split(' ');
const SONGS = [['Slow Water', 'The Lanterns'], ['Night Ferry', 'Ada Holm'], ['Copper Wire', 'North Pier'], ['Low Sun', 'The Lanterns']];
const st = { app: 'browser', tab: 0, words: 14, song: 0, playing: true, zoom: 1, scroll: 0, space: 0, light: false };
let S = { levels: { volume: .5, brightness: .85, keylight: .35 }, config: null, timer: 0 }, wasm, open = false, mods = {}, looping = false;

const now = () => performance.now() / 1000;
const enc = new TextEncoder(), dec = new TextDecoder();
function call(op, more) {
  const b = enc.encode(JSON.stringify({ op, time: now(), ...more }));
  const to = wasm.alloc(b.length); // may grow the memory, so take the view after
  new Uint8Array(wasm.memory.buffer, to, b.length).set(b);
  const n = wasm.call();
  const from = wasm.ptr();
  S = JSON.parse(dec.decode(new Uint8Array(wasm.memory.buffer, from, n)));
  S.events.forEach(e => ON[e.t]?.(e));
  paint();
  if (S.busy && !looping) { looping = true; requestAnimationFrame(loop); }
}
function loop() { call('tick'); if (S.busy) requestAnimationFrame(loop); else looping = false; }
const post = (frame, name, arg) => $(frame).contentWindow?.postMessage({ call: name, arg }, '*');

const ON = {
  hud({ msg }) { post('fhud', 'hud', msg); if (msg.kind === 'hide') hud.classList.remove('on'); else { place(msg); hud.classList.add('on'); } },
  step({ control, dir }) {
    if (control === 'tabs') { st.tab = (st.tab + dir + TABS.length) % TABS.length; st.scroll = 0; }
    if (control === 'undo') st.words = Math.max(1, Math.min(WORDS.length, st.words + dir));
    if (control === 'zoom') st.zoom = Math.max(.7, Math.min(1.8, st.zoom * (dir > 0 ? 1.1 : 1 / 1.1)));
    if (control === 'spaces') st.space = Math.max(-1, Math.min(1, st.space + dir));
    if (control === 'track' || control === 'seek') skip(dir);
    if (control === 'history') { st.tab = (st.tab + dir + TABS.length) % TABS.length; st.scroll = 0; }
    if (control === 'windows') { st.tab = (st.tab + dir + TABS.length) % TABS.length; st.scroll = 0; }
    if (control === 'apps') { const k = Object.keys(APPS); st.app = k[(k.indexOf(st.app) + dir + k.length) % k.length]; st.scroll = 0; }
    window_();
  },
  window({ slot }) { const s = $('win').style; if (!slot) { s.left = s.width = ''; return; } s.left = `calc(${(slot[0] + slot[1] / 2) * 100}%)`; s.width = `calc(${slot[1] * 100}% - 20px)`; },
  scroll({ amount }) { const max = Math.max(0, $('zoom').offsetHeight * st.zoom - $('body').clientHeight + 40); st.scroll = Math.max(0, Math.min(max, st.scroll - amount * 900)); },
  action({ id, on }) {
    if (id === 'play') st.playing = !st.playing; if (id === 'next') skip(1); if (id === 'previous') skip(-1);
    if (id === 'dark') { st.light = on; screen.classList.toggle('light', on); for (const f of ['fpanel', 'fhud']) post(f, 'theme', on ? 'light' : 'dark'); }
    if ((id === 'middle' || id === 'reopen') && st.app === 'browser') { st.tab = (st.tab + 1) % TABS.length; st.scroll = 0; }
    if (id === 'awake') $('awake').hidden = !on;
    if (id === 'screenoff') $('lock').classList.add('on');
    if (id === 'emoji' && st.app === 'notes') { WORDS.splice(st.words, 0, '🏔️'); st.words++; }
    if (id === 'lock') $('lock').classList.add('on');
    if (id === 'desktop' || id === 'mission') { screen.classList.add('gone'); setTimeout(() => screen.classList.remove('gone'), 1400); }
    if (id === 'screenshot') { const f = $('flash'); f.classList.remove('on'); f.offsetWidth; f.classList.add('on'); }
    window_();
  },
  haptic() { try { navigator.vibrate?.(6); } catch {} },
  status({ text }) { $('status').textContent = text; },
};
const skip = d => { st.song = (st.song + d + SONGS.length) % SONGS.length; st.playing = true; };

let placed = '';
const dress = () => { for (const f of ['fpanel', 'fhud']) post(f, 'accent', S.config?.accent ? '#2f7cf6' : null); };
function place(m) {
  const s = hud.style, side0 = m.edge === 'left' || m.edge === 'right', push = `${(m.push || 0) * 14}px`;
  s.setProperty('--px', side0 ? '0px' : push); s.setProperty('--py', side0 ? `${-(m.push || 0) * 14}px` : '0px');
  const key = `${m.kind}${m.edge || ''}${m.corner || ''}`; if (key === placed && hud.classList.contains('on')) return; placed = key;
  s.cssText = 'transition: none'; [`--ex`, `--ey`].forEach((k, i) => s.setProperty(k, [m.edge === 'left' ? '-22px' : m.edge === 'right' ? '22px' : '0px', side0 || m.kind === 'fan' ? '0px' : m.edge === 'bottom' ? '22px' : '-22px'][i]));
  hud.classList.remove('on'); hud.offsetWidth; s.transition = '';
  if (m.kind === 'fan') { const [v, h] = m.corner; s.width = s.height = '300px'; s[v === 't' ? 'top' : 'bottom'] = '0'; s[h === 'l' ? 'left' : 'right'] = '0';
    s.borderRadius = { tl: '0 0 300px 0', tr: '0 0 0 300px', bl: '0 300px 0 0', br: '300px 0 0 0' }[m.corner]; return; }
  const e = m.kind === 'level' ? m.edge : '', side = e === 'left' || e === 'right';
  [s.width, s.height] = side ? ['56px', '232px'] : e ? ['min(300px, 80%)', '56px'] : ['240px', '56px'];
  s.borderRadius = '28px';
  if (side) { s[e] = '14px'; s.top = 'calc(50% - 116px)'; } else { s.left = `calc(50% - min(${e ? 150 : 120}px, 40%))`; s[e === 'bottom' ? 'bottom' : 'top'] = e === 'bottom' ? '14px' : '44px'; }
}

function paint() {
  const l = S.levels;
  $('dim').style.opacity = 1 - (1 - (1 - l.brightness) * .72) * (.2 + .8 * l.dim);
  $('warm').style.opacity = l.warmth * .5;
  document.documentElement.style.setProperty('--key', l.keylight);
  $('zoom').style.transform = `translateY(${-st.scroll}px) scale(${st.zoom})`;
  $('wall').style.transform = `translateX(${-st.space * 7}%)`;
}
let lastWin = '';
function window_() {
  const key = JSON.stringify([st.app, st.tab, st.words, st.song, st.playing]); if (key === lastWin) return; lastWin = key;
  $('app').textContent = APPS[st.app][0];
  $('title').innerHTML = st.app === 'browser' ? TABS.map((t, i) => `<span class="${i === st.tab ? 'on' : ''}">${t[0]}</span>`).join('') : `<span>${APPS[st.app][0]}</span>`;
  $('zoom').innerHTML = st.app === 'browser' ? `<h2>${TABS[st.tab][1]}</h2>${TABS[st.tab][2].map(p => `<p>${p}</p>`).join('')}`
    : st.app === 'notes' ? `<h2>Lake weekend</h2><p>${WORDS.slice(0, st.words).join(' ')}<span class="caret"></span></p>`
    : `<div id="eq">${'<i></i>'.repeat(19)}</div><div class="song"><h2>${SONGS[st.song][0]}</h2><p style="margin:auto">${SONGS[st.song][1]}${st.playing ? '' : ', paused'}</p></div>`;
  $('dock').innerHTML = Object.entries(APPS).map(([k, a]) => `<button data-app="${k}" aria-pressed="${k === st.app}">${a[0]}</button>`).join('');
}
setInterval(() => { document.querySelectorAll('#eq i').forEach((b, i) => { b.style.height = `${st.playing ? 7 + 93 * S.levels.volume * Math.abs(Math.sin(now() * 2.1 + i * 1.7) * Math.cos(now() * 1.3 + i)) : 7}%`; }); }, 70);

let zoneKey = '';
function zones() {
  if (!S.config) return;
  const c = S.config, e = c.layers[S.layer].edges, w = `${c.width * 100 / 1.6}%`, h = `${c.width * 100}%`, key = JSON.stringify([c, S.layer]);
  if (key === zoneKey) return; zoneKey = key;
  $('well').style.inset = `${h} ${w}`; // percentages: top and bottom of the height, sides of the width
  const Z = [['left', `left:0;top:0;bottom:0;width:${w}`], ['right', `right:0;top:0;bottom:0;width:${w}`], ['top', `top:0;left:${w};right:${w};height:${h}`], ['bottom', `bottom:0;left:${w};right:${w};height:${h}`]];
  $('zones').innerHTML = Z.map(([n, s], i) => `<div class="z" data-z="${n}" style="${s}">${e[i] === 'none' ? '' : icon(e[i])}</div>`).join('');
  hint();
}
const LINE = { volume: 'volume', brightness: 'brightness', keylight: 'the key light', mic: 'the mic level', timer: 'a focus timer', scroll: 'scrolling', tabs: 'tabs', undo: 'undo and redo', zoom: 'zoom', spaces: 'spaces', track: 'tracks', seek: 'seeking', apps: 'switching apps', history: 'back and forward', window: 'snapping the window', output: 'speakers and headphones', warmth: 'a warmer screen', dim: 'extra dim', windows: 'the next window' };
let turn = 0;
function hint() {
  if (!S.config) return;
  const c = S.config, e = c.layers[S.layer].edges, names = ['left', 'right', 'top', 'bottom'];
  const lines = [1, 0, 2, 3].filter(i => e[i] !== 'none').map(i => `Drag the ${names[i]} edge<br>for ${LINE[e[i]]}`);
  if (c.fan_corner) lines.push(`Hold the ${{ tl: 'top left', tr: 'top right', bl: 'bottom left', br: 'bottom right' }[c.fan_corner]} corner,<br>then slide to pick`);
  if (c.taps.some(a => a !== 'none')) lines.splice(1, 0, matchMedia('(pointer: coarse)').matches ? 'Tap the middle twice<br>with four fingers' : 'Hold 4 on the keyboard and click<br>twice, for four fingers');
  $('say').innerHTML = c.on ? lines[turn++ % lines.length] || 'Open Rim in the menu bar<br>to give an edge a job' : 'Rim is paused';
}
setInterval(() => { if (!fingers.size) hint(); }, 4200);

// ---- the trackpad
const fingers = new Map(); let pump = 0, many = 1;
// A mouse has one finger to give. Holding 3 or 4 lends it the rest.
addEventListener('keydown', e => { if (e.key === '3' || e.key === '4') many = +e.key; });
addEventListener('keyup', e => { if (e.key === '3' || e.key === '4') many = 1; }); addEventListener('blur', () => { many = 1; });
pad.addEventListener('pointerenter', () => window.focus());
const at = e => { const r = pad.getBoundingClientRect(); return [(e.clientX - r.left) / r.width, 1 - (e.clientY - r.top) / r.height].map(v => Math.max(0, Math.min(1, v))); };
function frame() {
  const pts = [...fingers].map(([id, p]) => [id % 1e6, ...p]);
  for (let i = 1; pts.length === 1 && i < fingers.many;) { const [, x, y] = pts[0]; for (; i < fingers.many; i++) pts.push([2e6 + i, x + i * .07 * (x > .6 ? -1 : 1), y]); }
  call('frame', { pts, ...mods });
  if (open) { post('fpanel', 'touch', pts.map(p => [p[1], p[2]])); post('fpanel', 'levels', S.levels); }
  $('fingers').innerHTML = pts.map(p => `<i style="left:${p[1] * 100}%;top:${(1 - p[2]) * 100}%"></i>`).join('');
  const p = pts[0], w = S.config.width;
  document.querySelectorAll('.z').forEach(z => z.classList.toggle('on', !!p && fingers.zone === z.dataset.z));
}
// A real trackpad reports a resting finger too, and holds rely on it.
function run() { if (!fingers.size) { pump = 0; return; } frame(); pump = requestAnimationFrame(run); }
pad.addEventListener('pointerdown', e => {
  if (!wasm) return; e.preventDefault(); try { pad.setPointerCapture(e.pointerId); } catch {}
  if ($('lock').classList.contains('on')) { $('lock').classList.remove('on'); return; }
  mods = { shift: e.shiftKey, alt: e.altKey };
  const p = at(e), w = S.config.width; fingers.set(e.pointerId, p); fingers.many = many;
  fingers.zone = p[0] < w / 1.6 ? 'left' : p[0] > 1 - w / 1.6 ? 'right' : p[1] > 1 - w ? 'top' : p[1] < w ? 'bottom' : '';
  if (!pump) run();
});
pad.addEventListener('pointermove', e => { if (fingers.has(e.pointerId)) { mods = { shift: e.shiftKey, alt: e.altKey }; fingers.set(e.pointerId, at(e)); } });
for (const n of ['pointerup', 'pointercancel']) pad.addEventListener(n, e => { if (fingers.delete(e.pointerId) && !fingers.size) { cancelAnimationFrame(pump); pump = 0; frame(); call('app', { app: APPS[st.app][1] }); zones(); } });

// ---- the panel
const state = () => post('fpanel', 'state', { config: S.config, levels: S.levels, layer: S.layer, timer: S.timer, trusted: true, login: false, trackpad: true, app: { bundle: APPS[st.app][1], name: APPS[st.app][0] } });
function toggle(to = !open) { if (open === to) return; open = to; panel.classList.toggle('shut', !open); $('rim').setAttribute('aria-expanded', open); if (open) { state(); post('fpanel', 'opened', S.layer); } }
$('rim').onclick = () => toggle();
$('dock').onclick = e => { const b = e.target.closest('button'); if (!b) return; st.app = b.dataset.app; st.scroll = 0; st.zoom = 1; call('app', { app: APPS[st.app][1] }); window_(); turn = 0; zones(); if (open) state(); };
$('lock').onclick = () => $('lock').classList.remove('on');
screen.addEventListener('pointerdown', e => { if (open && !e.target.closest('#panel, #rim, #dock')) toggle(false); });
addEventListener('message', e => {
  const d = e.data; if (!d?.rim || ![$('fpanel').contentWindow, $('fhud').contentWindow].includes(e.source)) return;
  const m = d.msg;
  if (m.op === 'ready') { dress(); post(d.rim === 'hud' ? 'fhud' : 'fpanel', 'theme', st.light ? 'light' : 'dark'); if (d.rim === 'panel' && wasm) state(); }
  if (!wasm) return;
  if (m.op === 'config') { call('config', { config: m.config }); try { localStorage.rim = JSON.stringify(S.config); } catch {} zones(); dress(); return; }
  if (m.op === 'size') { panel.style.height = `${m.h}px`; panel.style.scale = Math.min(1, Math.max(.62, (screen.clientHeight - 50) / m.h)); return; }
  if (m.op === 'level') { call('level', { control: m.control, value: m.value }); return; }
  if (m.op === 'run') call('run', { id: m.id });
  if (m.op === 'scene') call('scene', { name: m.name });
  if (m.op === 'quit' || m.op === 'close') return toggle(false);
  state();
});

const tock = () => { const d = new Date(); $('clock').textContent = d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }); $('lock').firstChild.textContent = `${d.getHours()}:${String(d.getMinutes()).padStart(2, '0')}`; if (wasm) { call('tick'); if (open) state(); } };
$('keys').innerHTML = '<i></i>'.repeat(innerWidth < 520 ? 14 : 28); $('awake').innerHTML = icon('awake'); window_(); tock();
WebAssembly.instantiate(Uint8Array.from(atob(ENGINE), c => c.charCodeAt(0))).then(r => {
  wasm = r.instance.exports; call('tick');
  let cfg = null; try { cfg = JSON.parse(localStorage.rim); } catch {}
  if (!cfg) { cfg = structuredClone(S.config);
    cfg.layers.push({ app: 'demo.browser', name: 'Browser', edges: ['brightness', 'scroll', 'window', 'tabs'] }, { app: 'demo.notes', name: 'Notes', edges: ['zoom', 'volume', 'window', 'undo'] }); }
  call('config', { config: cfg }); st.app = 'music'; call('app', { app: APPS.music[1] }); window_(); zones(); dress(); setInterval(tock, 1000); state();
}).catch(e => { $('say').textContent = 'The engine could not start in this browser.'; console.error(e); });
}
