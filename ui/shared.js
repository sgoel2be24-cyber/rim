// Shared by the panel and the HUD, in the Mac app and in the browser demo.
const P = {
  none: '<circle cx="12" cy="12" r="1.6" fill="currentColor" stroke="none"/>',
  volume: '<path d="M4.5 9.7v4.6h3l4 3.3V6.4l-4 3.3z"/><path class="w1" d="M15 9.4a3.8 3.8 0 0 1 0 5.2"/><path class="w2" d="M17.6 6.9a7.3 7.3 0 0 1 0 10.2"/>',
  headphones: '<path d="M4.8 14.6v-2.4a7.2 7.2 0 0 1 14.4 0v2.4"/><rect x="4" y="13.2" width="4" height="6" rx="1.9"/><rect x="16" y="13.2" width="4" height="6" rx="1.9"/>',
  output: '<rect x="6.6" y="3.8" width="10.8" height="16.4" rx="3"/><circle cx="12" cy="14.2" r="2.9"/><circle cx="12" cy="7.6" r=".9" fill="currentColor"/>',
  warmth: '<path d="M4 17.4h16M7.4 14.2a4.6 4.6 0 0 1 9.2 0M12 5v2M5.4 7.8l1.4 1.4M18.6 7.8l-1.4 1.4M8.4 20.4h7.2"/>',
  dim: '<circle cx="12" cy="12" r="7.2"/><path d="M12 4.8a7.2 7.2 0 0 1 0 14.4z" fill="currentColor"/>',
  windows: '<rect x="4" y="4.8" width="11.4" height="9.4" rx="2.2"/><path d="M8.6 17.4a2.2 2.2 0 0 0 2 1.8h7.2a2.2 2.2 0 0 0 2.2-2.2v-5a2.2 2.2 0 0 0-1.6-2.1"/>',
  screenoff: '<rect x="4" y="5" width="16" height="11" rx="2.2"/><path d="M9 19.4h6M9.6 12.9l4.8-4.8"/>',
  emoji: '<circle cx="12" cy="12" r="7.4"/><path d="M8.8 13.6a3.7 3.7 0 0 0 6.4 0"/><path d="M9.5 9.6v.4M14.5 9.6v.4" stroke-width="2.2"/>',
  mute: '<path d="M4.5 9.7v4.6h3l4 3.3V6.4l-4 3.3z"/><path d="m15.4 9.8 4.4 4.4m0-4.4-4.4 4.4"/>',
  brightness: '<circle cx="12" cy="12" r="3.6"/><path d="M12 4v1.6M12 18.4V20M4 12h1.6M18.4 12H20M6.3 6.3l1.2 1.2M16.5 16.5l1.2 1.2M17.7 6.3l-1.2 1.2M7.5 16.5l-1.2 1.2"/>',
  keylight: '<rect x="4" y="12" width="16" height="6.5" rx="2"/><path d="M7.5 15.2h9M12 5.5v2.6M7.4 7l1.3 2M16.6 7l-1.3 2"/>',
  mic: '<rect x="9.4" y="4" width="5.2" height="10" rx="2.6"/><path d="M6.5 11.5a5.5 5.5 0 0 0 11 0M12 17v3"/>',
  timer: '<circle cx="12" cy="13" r="6.8"/><path d="M12 9.4V13l2.3 1.6M10 3.8h4"/>',
  scroll: '<rect x="7.6" y="4" width="8.8" height="16" rx="4.4"/><path d="M12 7.6v3"/>',
  tabs: '<rect x="4" y="8.5" width="12.5" height="10.5" rx="2.4"/><path d="M8 5.2h9.6A2.4 2.4 0 0 1 20 7.6V15"/>',
  undo: '<path d="M8 5 4.6 8.4 8 11.8"/><path d="M5 8.4h9.2a5 5 0 0 1 0 10H9"/>',
  zoom: '<circle cx="10.8" cy="10.8" r="5.8"/><path d="m15.2 15.2 4.3 4.3M10.8 8.5v4.6M8.5 10.8h4.6"/>',
  spaces: '<rect x="8" y="6.5" width="8" height="11" rx="2"/><path d="M4.6 8.5v7M19.4 8.5v7"/>',
  seek: '<path d="M4 12h16M8 9v6M16 9v6"/><circle cx="12" cy="12" r="2.4" fill="currentColor"/>',
  apps: '<rect x="4.4" y="8" width="8.6" height="8.6" rx="2.6"/><path d="M11 5.4h6.2a2.4 2.4 0 0 1 2.4 2.4v5.8"/>',
  history: '<path d="M10.6 6.4 5 12l5.6 5.6M5.4 12H19"/>',
  window: '<rect x="4" y="5.4" width="16" height="13.2" rx="2.8"/><path d="M12 5.4v13.2"/>',
  track: '<path d="M5.5 7.2v9.6l6.5-4.8zM12.4 7.2v9.6l6.5-4.8z"/>',
  play: '<path d="M5 7.2v9.6l6.8-4.8zM15.6 7.4v9.2M19 7.4v9.2"/>',
  next: '<path d="M6 7v10l7.6-5zM17.5 7v10"/>',
  previous: '<path d="M18 7v10l-7.6-5zM6.5 7v10"/>',
  snapback: '<path d="M4.6 5.4v4.4H9"/><path d="M5 9.6a7.4 7.4 0 1 1-.4 4"/><path d="M12 8.6V12l2.2 1.4"/>',
  awake: '<path d="M5.5 9.5h10.6v4.6a4.4 4.4 0 0 1-4.4 4.4H9.9a4.4 4.4 0 0 1-4.4-4.4z"/><path d="M16.1 11h1.2a2.1 2.1 0 0 1 0 4.2h-1.4M8.8 4.4v2.2M12.6 4.4v2.2"/>',
  dark: '<path d="M19 14.2A7.4 7.4 0 1 1 9.8 5a5.9 5.9 0 0 0 9.2 9.2z"/>',
  lock: '<rect x="6" y="10.6" width="12" height="8.4" rx="2.4"/><path d="M8.8 10.6V8.2a3.2 3.2 0 0 1 6.4 0v2.4"/>',
  screenshot: '<path d="M5 8.6V7a2 2 0 0 1 2-2h1.6M15.4 5H17a2 2 0 0 1 2 2v1.6M19 15.4V17a2 2 0 0 1-2 2h-1.6M8.6 19H7a2 2 0 0 1-2-2v-1.6"/><circle cx="12" cy="12" r="2.6"/>',
  middle: '<rect x="6.4" y="3.8" width="11.2" height="16.4" rx="5.6"/><rect x="10.7" y="7" width="2.6" height="5" rx="1.3" fill="currentColor"/>',
  copy: '<rect x="8.6" y="8.6" width="10.6" height="10.6" rx="2.6"/><path d="M15.4 5.6a2 2 0 0 0-1.8-1H7a2.4 2.4 0 0 0-2.4 2.4v6.6a2 2 0 0 0 1 1.8"/>',
  paste: '<path d="M9 5.8H7.8a2 2 0 0 0-2 2v9.8a2 2 0 0 0 2 2h8.4a2 2 0 0 0 2-2V7.8a2 2 0 0 0-2-2H15"/><rect x="9" y="4.2" width="6" height="3.4" rx="1.4"/><path d="M9.2 12h5.6M9.2 15.4h3.6"/>',
  reopen: '<path d="M4.4 18.2V8a2.4 2.4 0 0 1 2.4-2.4h4l1.6 2.6h4.8A2.4 2.4 0 0 1 19.6 10.6v7.6z"/><path d="M12 11.2v4.4M9.8 13.4h4.4"/>',
  spotlight: '<circle cx="10.8" cy="10.8" r="5.8"/><path d="m15.2 15.2 4.3 4.3"/>',
  mission: '<rect x="4.4" y="5.4" width="6.6" height="5" rx="1.4"/><rect x="13" y="5.4" width="6.6" height="5" rx="1.4"/><rect x="7.6" y="13.4" width="8.8" height="5.4" rx="1.4"/>',
  desktop: '<rect x="4" y="5" width="16" height="11" rx="2.2"/><path d="M9 19.4h6"/>',
  scene: '<path d="M4.4 17.6 9 10.8l3.2 4.6 2.2-2.9 5.2 5.1z"/><circle cx="15.6" cy="7.6" r="1.9"/>',
  app: '<rect x="5" y="5" width="14" height="14" rx="4.2"/><path d="M9.4 14.6 14.6 9.4M10.6 9.4h4v4"/>',
  shortcut: '<path d="M12.8 4.4 6.6 13h4.6l-1 6.6 6.4-9H12z"/>',
  fan: '<path d="M5 5h13.5A13.5 13.5 0 0 1 5 18.5zM5 5l9.6 9.5"/>',
  sliders: '<path d="M5 8.4h7M16.6 8.4H19M5 15.6h2.4M12 15.6h7"/><circle cx="14.3" cy="8.4" r="2.2"/><circle cx="9.7" cy="15.6" r="2.2"/>',
  plus: '<path d="M12 6.5v11M6.5 12h11"/>', x: '<path d="m8 8 8 8m0-8-8 8"/>', back: '<path d="m13.8 7-5 5 5 5"/>', down: '<path d="m8.4 10.4 3.6 3.6 3.6-3.6"/>',
  power: '<path d="M12 4.6v6.6M8 7.2a6.6 6.6 0 1 0 8 0"/>', right: '<path d="m10.2 7 5 5-5 5"/>', left: '<path d="m13.8 7-5 5 5 5"/>',
};
const icon = n => `<svg viewBox="0 0 24 24" aria-hidden="true">${P[n] || P.none}</svg>`;

const CONTROLS = { none: 'Nothing', volume: 'Volume', output: 'Output', mic: 'Mic level', brightness: 'Brightness', dim: 'Extra dim', warmth: 'Warmth', keylight: 'Key light',
  timer: 'Focus timer', track: 'Tracks', seek: 'Seek', scroll: 'Scroll', window: 'Snap', windows: 'Windows', apps: 'Apps', spaces: 'Spaces',
  tabs: 'Tabs', history: 'Back', undo: 'Undo', zoom: 'Zoom' };
const ACTIONS = { none: 'Nothing', mute: 'Mute', mic: 'Mute mic', output: 'Next output', play: 'Play, pause', previous: 'Previous', next: 'Next', snapback: 'Snap back',
  scene: 'Next scene', timer: 'Timer', awake: 'Stay awake', dark: 'Dark mode', screenoff: 'Screen off', lock: 'Lock', screenshot: 'Screenshot', emoji: 'Emoji',
  middle: 'Middle click', copy: 'Copy', paste: 'Paste', reopen: 'Reopen tab', spotlight: 'Spotlight', mission: 'Mission Control', desktop: 'Desktop',
  app: 'Open app…', shortcut: 'Shortcut…' };
const LEVELS = ['volume', 'brightness', 'keylight', 'mic', 'warmth', 'dim'];
const actionName = id => { const [k, v] = split(id); return v || ACTIONS[k] || id; };
const split = id => { const i = id.indexOf(':'); return i < 0 ? [id, ''] : [id.slice(0, i), id.slice(i + 1)]; };

// Follows a moving target once per screen frame. Touches arrive unevenly and out of step with the screen,
// so this is a spring that also knows how fast the target is moving: even motion, about 20 ms behind the finger.
function follow(draw, pull = 50) {
  let at = null, to = 0, speed = 0, going = 0, heard = 0, last = 0, on = false;
  const tick = t => {
    const dt = Math.min(.05, Math.max(0, (t - last) / 1000)), n = Math.max(1, Math.ceil(dt * 480)), h = dt / n; last = Math.max(last, t);
    if (t - heard > 40) going *= Math.exp(-dt / .015); // no news: the finger has stopped
    for (let i = 0; i < n; i++) { speed += (pull * pull * (to - at) + 2 * pull * (going * .55 - speed)) * h; at += speed * h; }
    if (Math.abs(to - at) < .0005 && Math.abs(speed) < .02) { at = to; speed = going = 0; }
    draw(at, to, dt);
    if (at === to && !speed) on = false; else requestAnimationFrame(tick);
  };
  const set = (v, jump) => {
    const t = performance.now(), gap = Math.max(2, t - heard) / 1000; heard = t;
    if (at === null || jump) { at = to = v; speed = going = 0; draw(at, to, 0); return; }
    going += (Math.max(-6, Math.min(6, (v - to) / gap)) - going) * (1 - Math.exp(-gap / .03)); to = v;
    if (!on && at !== to) { on = true; last = t; requestAnimationFrame(tick); }
  };
  set.redraw = () => { if (at !== null) draw(at, to, 0); };
  return set;
}

// The app calls rim.<name>(arg) directly. The demo posts the same calls to the frame.
const send = msg => {
  const h = window.webkit?.messageHandlers?.rim;
  if (h) h.postMessage(JSON.stringify(msg));
  else if (parent !== window) parent.postMessage({ rim: NAME, msg }, '*');
};
window.rim = {
  theme(t) { document.documentElement.dataset.theme = t; },
  /** The Mac's accent colour, or null for plain ink. */
  accent(c) { const s = document.documentElement.style; if (c) { const [r, g, b] = [1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16)), ink = r * .3 + g * .59 + b * .11 > 165 ? '#15191d' : '#fff'; s.setProperty('--fill', c); s.setProperty('--on', ink); s.setProperty('--onfill', ink); } else for (const k of ['--fill', '--on', '--onfill']) s.removeProperty(k); },
};
addEventListener('message', e => { if (e.source === parent && e.data?.call in rim) rim[e.data.call](e.data.arg); });
