# Rim

The edges of your trackpad, as glass sliders. A Mac menu bar app, inspired by [Brink](https://zerowing.in/brink/), written from scratch.

- **Edges.** Slide along any edge. Each one can be volume, sound output, mic level, brightness, extra dim, warmth, key light, a focus timer, tracks, seeking, scrolling, snapping the window, the next window, the app switcher, spaces, tabs, back and forward, undo or zoom.
- **Sound output.** Slide to step through your speakers and headphones by name.
- **Warmth and extra dim.** Night Shift as a slider, and a screen darker than its lowest brightness. Extra dim goes when Rim quits.
- **Snap.** Slide to walk the front window from the left third, through full, to the right third. Snap back returns it.
- **App layers.** Give an app its own edges. They switch as you switch apps.
- **Fan.** Hold the top left corner and a glass fan opens. Slide to an action, lift to run it.
- **Taps anywhere.** Tap three fingers once, twice or three times, or four fingers once or twice. Each can do any action. To start with, three fingers three times plays or pauses, and four fingers twice takes a screenshot; the rest are off.
- **Corners.** Two taps in a corner for one action, three for another, including opening an app or running a Shortcut.
- **Out of the way.** Rim only uses taps macOS leaves free, and ignores swipes, clicks and resting fingers. For a third of a second after each key you type, it starts nothing new.
- **Snap back.** Undo the last slide. For levels, again to redo it.
- **Scenes.** Save volume, brightness, key light and warmth together. They fade in. Right-click one to remove it.
- **Focus timer.** Drag the top edge to set minutes. The menu bar counts down.
- **In the panel.** Drag its bars with the pointer. Under Feel, the sliders can take the Mac's accent colour.
- **Fine steps.** Hold ⇧⌥ while you slide.
- **Magic Mouse.** Slide along its two sides, once switched on under Feel.

## Install

Unzip, move Rim to Applications, then clear the download flag. Rim is not notarized, so macOS blocks it otherwise.

```bash
xattr -dr com.apple.quarantine /Applications/Rim.app
```

```bash
open /Applications/Rim.app
```

Volume, output, brightness, extra dim, warmth, key light, mic, scenes and the timer work straight away. Windows, shortcuts, tracks, seeking, scrolling and a still pointer need Accessibility access; the panel asks for it. macOS ties that permission to the exact build, so after replacing the app with a new build, remove Rim from the Accessibility list and allow it again.

Needs macOS 13 or later. Liquid Glass needs macOS 26; before that Rim uses the system blur.

## Quit and update

Press the power button in the panel, ⌘Q while the panel is open, or right-click the menu bar icon and choose Quit Rim. If none of them works, run `killall Rim`; settings are saved as you change them. Opening a second copy of Rim closes the first.

## If something does not work

In the panel, open Feel and choose Copy a health check. If the app will not open, run the same check from Terminal:

```bash
/Applications/Rim.app/Contents/MacOS/Rim --check
```

It reads each level and writes the same value back, and lists what this Mac allows. The one from the panel also says how evenly the last slide was drawn. Crashes are noted in `~/Library/Logs/Rim.log`.

If the panel looks solid instead of like glass, turn off Reduce transparency in System Settings, Accessibility, Display.

`Rim --play <folder>` runs made-up gestures through the app and saves a picture of each. It moves the front window, changes the volume and flips dark mode, then puts them back. GitHub's Macs run it on every change, on macOS 15 and 26. They have no trackpad, brightness or key light, so those need a real Mac.

## Build

```bash
scripts/app.sh
```

```bash
scripts/demo.sh
```

The first makes `dist/Rim.app`, on a Mac or on Linux (which also needs `cargo install apple-codesign`). The second makes the browser demo. Tests: `cargo test`.

## Layout

| Path | What it is |
| --- | --- |
| `core/` | Gesture engine, settings and controller. No Mac code, fully tested |
| `app/` | The Mac app: `sys.rs` is the C side, `mac.rs` the windows and menu bar |
| `ui/` | Panel and HUD, used by both the app and the demo |
| `wasm/`, `demo/` | The same core compiled for the browser, and a drawn Mac around it |
| `.github/workflows/` | Builds Rim on GitHub's Macs, plays gestures through it and takes pictures |
| `scripts/sdk/` | Linker stubs for building on Linux, written by `scripts/stubs.py` |

Settings live in `~/Library/Application Support/Rim/config.json`.

## Limits

- It uses private Apple frameworks for trackpad frames, haptics, brightness, warmth and key light. That rules out the App Store, and an update to macOS could break them.
- Brightness on other makers' monitors needs Apple silicon, exactly one such monitor, and a monitor that answers DDC.
- If Look up is set to a three-finger tap in Trackpad settings, macOS looks the word up as well. The panel says so when that is the case.
- With tap to click on, single taps in a corner that has an action do not click.
