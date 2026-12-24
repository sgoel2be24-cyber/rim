#!/bin/sh
# Builds the browser demo into dist/demo.
set -e
cd "$(dirname "$0")/.."
cargo build --release -q -p rim-wasm --target wasm32-unknown-unknown
rm -rf dist/demo; mkdir -p dist/demo
cp demo/index.html demo/demo.js dist/demo/
python3 - <<'P'
import base64, re
shared = open('ui/shared.js').read()
for f in ('panel', 'hud'):
    open(f'dist/demo/{f}.html', 'w').write(open(f'ui/{f}.html').read().replace('/*SHARED*/', shared))
w = base64.b64encode(open('target/wasm32-unknown-unknown/release/rim_wasm.wasm', 'rb').read()).decode()
icons = shared[shared.index('const P = {'):shared.index('const CONTROLS')].replace('<svg viewBox', '<svg class="i" viewBox')
open('dist/demo/engine.js', 'w').write(f"// core/ compiled to WebAssembly, and the icon set from ui/shared.js. Built by scripts/demo.sh.\nconst ENGINE = '{w}';\n{icons}")
P
