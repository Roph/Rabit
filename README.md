# Rabit v1.0

**Rabit** is a fast, native Windows guitar tablature workstation and MIDI player written in Rust (`egui` / `eframe`), built for full **TabIt (`.tbt`)** compatibility alongside Standard MIDI import/export, cross-track smart paste, and direct named-pipe MIDI streaming to **rSynth**.

![Rabit Main Workspace](screenshots/main-workspace.png)

> **Looking for the full manual?** Open [`USER_GUIDE.html`](USER_GUIDE.html) in any browser for a complete, searchable walkthrough of every editor feature, dialog, MIDI controller tool, and keyboard shortcut.

---

## Key Features

- **Full TabIt (`.tbt`) Compatibility & Smart MIDI Import** — Reads and writes `.tbt` (`0x68`–`0x72`) tablature files, imports `.mid`/`.midi` files (**As a new song...** with 7-string percussion, Free-Form 7-string range fitting, and non-ringing detection, or **To current song...** with per-track routing up to 16 tracks), detects muted (`x`) hits and duration-matching stops (`*`), exports Standard MIDI (`.mid`) and ASCII tablature (`.txt`), and links to [TabArea](https://tabarea.net/) plus bundled sample songs.
- **Smart Cross-Track Copy & Paste** — When pasting (`Ctrl+C` / `Ctrl+X` / `Ctrl+V`) between tracks with different string counts or tunings, Rabit automatically offers to retarget notes to preserve sounding pitches or fall back to TabIt's raw string-index paste.
- **Multi-Tab Workspace & Quick Track Controls** — Open multiple `.tbt` or imported songs simultaneously in an animated tab strip with track instrument emojis, drag-to-reorder tabs, sticky track banner buttons to **Mute** (silencing ringing notes immediately), **Solo**, **Hide/Show Text Lines**, and smoothly **Collapse/Expand** tracks, plus Windows single-instance IPC forwarding.
- **Fast Tablature Entry** — Supports 6/7-string guitars, 4/5-string basses, 5-string banjos, and 6/7-line GM percussion tracks (Channel 10 drum kit bank selection), smart two-digit fret input, muted (`x`) / stop (`*`) markers, custom tuning presets, and a Chord / Scale insertion helper.
- **Full String & Track Effects** — Hammer-ons, pull-offs, bends, slides, vibrato, harmonics, tremolo, slap, tap, whammy, plus unified per-space Track Effects (Tempo + Tap Tempo, Instrument + Bank Select, Volume, Stroke Up/Down cues, Pitch Bend, Modulation, Pan, Reverb, and Chorus).
- **Fade/Slide Controller Automation** — Smoothly ramp Volume, Pan, Modulation, Reverb, Chorus, or Pitch Bend across a selection with Linear, Accel, or Decel curves and optional up to `10x` resolution subdivision.
- **Alternate-Time Regions (ATRs)** — Fit arbitrary tuplets (`3:2` triplets, `2:1` 32nds, or custom `X:Y` ratios) into underlying spaces with track-specific guide-bar markers and clean partial ATR clearing via `Spacebar`.
- **Direct rSynth Audio & MIDI Playback** — Play single tracks or full songs through standard Windows MIDI devices or zero-driver **rSynth (Direct Link)** (`\\.\pipe\rsynth-midi`) with automatic fallback prompt if rSynth isn't running, configurable metronome with beat-1 accenting, and vertical track scrolling while playing.
- **Custom Themes & Live Scaling** — Customize all 14 UI/canvas colors (with Copy/Paste color buttons), font sizes, and column padding; share themes and custom tunings as JSON files under `%APPDATA%\rabit\`.

![Rabit Multi-Tab Workspace and Track Effects](screenshots/track-effects.png)

---

## Essential Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `0` – `9` | Enter fret number or drum key (two digits combine automatically) |
| `x` / `*` | Enter muted string (`x`) or stop-ring (`*`) |
| `Space` / `BkSp` | Clear note, text, or cleanly aligned ATR slice / Clear fret & effect |
| `F` / `Shift+F` | Open Track Effects at cursor (`Shift+F` pre-selects last effect) |
| `Ctrl+Backspace` | Clear Track Effects at cursor or across selection |
| `Ins` / `Del` | Shift notes right / left (`Ctrl` applies across all tracks) |
| `Shift+Ins` / `Shift+Del` | Shift bar lines right / left across the song |
| `Ctrl+Up` / `Ctrl+Down` | Move note to adjacent string while preserving pitch |
| `\|` / `[` / `]` | Toggle Bar Line / Open Repeat / Close Repeat |
| `Ctrl+B` / `Ctrl+D` | Toggle Staff Break (double bar) / Duplicate current bar |
| `Ctrl+A` / `Ctrl+G` / `Ctrl+#` | Track Properties / Go to Bar / Time at Cursor & Song Duration |
| `F5` / `F6` / `F8` | Play Current Track / Play All Tracks / Stop Playback (click Guide Bar while playing to seek) |
| `Ctrl+MouseWheel` / `Ctrl+0` | Zoom (`60%`–`220%` in `5%` steps) / Reset zoom to `100%` |
| `Ctrl+Tab` / `Ctrl+W` | Switch between open song tabs / Close active tab |

---

## Build & Run on Windows

### Prerequisites
- [Rust & Cargo](https://rustup.rs/) (2021 edition, MSVC toolchain recommended on Windows)

### Compiling

```powershell
git clone https://github.com/your-username/rabit.git
cd rabit
cargo run --release
```

For quick debug iterations:

```powershell
cargo run
```

### Bundling Sample `.tbt` Files (Optional)
Drop any `.tbt` files into `assets\tbt\` (nested subfolders supported) before compiling. `build.rs` automatically discovers and embeds them into the binary, making them clickable under **File → Options → Songs**.

---

## Project Structure & User Data

```text
rabit/
├── assets/
│   ├── logo.ico           # Windows application & taskbar icon
│   ├── logo.png           # Embedded window & About dialog artwork
│   └── tbt/               # Optional compile-time bundled sample .tbt songs
├── src/
│   ├── main.rs            # Single-instance check, viewport setup, embedded assets
│   ├── ipc.rs             # Windows mutex, named-pipe opener, clipboard helper
│   ├── model.rs           # Song/Track/BarLine structs, ATR math, GM lists & emojis
│   ├── tbt.rs             # .tbt binary reader/writer, MIDI & ASCII exporters
│   ├── midi.rs            # Playback engine, metronome, midir & rSynth Direct Link
│   ├── midi2tab.rs        # Standard MIDI (.mid) importer & cross-track pitch retargeting
│   ├── theme.rs           # Options, JSON themes & user tuning preset persistence
│   ├── editor.rs          # Undo/Redo, Fade/Slide FX, smart paste & MIDI song import
│   └── ui/
│       ├── mod.rs         # Title/menu bar, toolbar, multi-tab strip & shortcuts
│       ├── canvas.rs      # Tablature grid rendering, beat ticks & context menus
│       └── dialogs.rs     # Track Props/FX, MIDI Import, Fade/Slide, Options & modals
├── USER_GUIDE.html        # Detailed single-file HTML documentation
├── RSYNTH_DIRECT_LINK.md  # Named-pipe MIDI protocol specification for rSynth
├── build.rs
└── Cargo.toml
```

User configuration and shareable presets live in `%APPDATA%\rabit\`:
- `options.json` — Editor, playback, metronome, and MIDI preferences (`"debug": true` writes `.tbt` diagnostics to `debug\`)
- `themes\*.json` — Individual color theme files
- `tuning\*.json` — Custom and default tunings per instrument type

---

## Credits & Acknowledgements

- Built for [TabIt](https://www.tabit.net/) (`.tbt`) interoperability — community tabs available at [tabarea.net](https://tabarea.net/).
- `.tbt` binary format research thanks to [Brenton Bostick](https://github.com/bostick/tabit-file-format).
- Named-pipe direct MIDI protocol documented in [`RSYNTH_DIRECT_LINK.md`](RSYNTH_DIRECT_LINK.md).
