// Draws the menu bar glyph and the app icon. Run: node scripts/icons.js
const { chromium } = require('playwright'), fs = require('fs'), path = require('path');
const out = path.join(__dirname, '../app/assets');
const menu = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" width="100%" height="100%" fill="none" stroke="#000" stroke-linecap="round"><rect x="1.75" y="3.25" width="14.5" height="11.5" rx="3.4" stroke-width="1.3"/><path d="M13.4 6.6v4.8" stroke-width="2"/></svg>`;
const app = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="100%" height="100%"><defs>
<linearGradient id="a" x2="0" y2="1"><stop stop-color="#f2b48c"/><stop offset=".45" stop-color="#7fa3a4"/><stop offset="1" stop-color="#17323d"/></linearGradient>
<linearGradient id="g" x2=".4" y2="1"><stop stop-color="#fff" stop-opacity=".62"/><stop offset="1" stop-color="#fff" stop-opacity=".16"/></linearGradient>
<clipPath id="c"><rect x="100" y="100" width="824" height="824" rx="186"/></clipPath></defs>
<g clip-path="url(#c)"><rect x="100" y="100" width="824" height="824" fill="url(#a)"/><circle cx="640" cy="372" r="92" fill="#ffe9d2"/>
<path d="M100 610q210-170 420-40t404-70v424H100z" fill="#3c6571"/><path d="M100 740q240-130 470-20t354-60v264H100z" fill="#1c3b47"/></g>
<rect x="232" y="322" width="560" height="380" rx="96" fill="url(#g)" stroke="#fff" stroke-opacity=".75" stroke-width="10"/>
<rect x="676" y="394" width="56" height="236" rx="28" fill="#fff" fill-opacity=".3"/><rect x="676" y="486" width="56" height="144" rx="28" fill="#fff"/></svg>`;
(async () => {
  const b = await chromium.launch(); fs.mkdirSync(out, { recursive: true });
  const shot = async (svg, n) => { const p = await b.newPage({ viewport: { width: n, height: n } }); await p.setContent(`<style>*{margin:0}svg{display:block}</style>${svg}`); const r = await p.screenshot({ omitBackground: true }); await p.close(); return r; };
  fs.writeFileSync(`${out}/menu.png`, await shot(menu, 54));
  // .icns is a header and a list of tagged PNGs.
  const parts = [];
  for (const [tag, n] of [['ic11', 32], ['ic12', 64], ['ic07', 128], ['ic08', 256], ['ic09', 512], ['ic10', 1024]]) {
    const png = await shot(app, n), head = Buffer.alloc(8); head.write(tag); head.writeUInt32BE(png.length + 8, 4); parts.push(head, png);
  }
  const body = Buffer.concat(parts), head = Buffer.alloc(8); head.write('icns'); head.writeUInt32BE(body.length + 8, 4);
  fs.writeFileSync(`${out}/Rim.icns`, Buffer.concat([head, body]));
  fs.writeFileSync(`${out}/icon.png`, await shot(app, 256));
  await b.close();
})();
