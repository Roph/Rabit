# Rabit v0.6

Modern native Windows guitar tablature editor and MIDI player built in Rust with `egui`/`eframe` and `egui-phosphor`, maintaining full `.tbt` (TabIt) read/write and MIDI parity while adding modern editing ergonomics and direct named-pipe MIDI streaming to **rSynth**.

## Folder Layout (`C:\projects\rabit`)

```text
rabit/
├── assets/
│   ├── logo.ico
│   └── logo.png           # Embedded at compile time via build.rs (plus runtime fallback)
├── src/
│   ├── main.rs            # Borderless native window entry point, app_id, & embedded icon loader
│   ├── model.rs           # Song, Track, BarLine, ATR fractional positions, GM Instruments & Drum Kits
│   ├── tbt.rs             # Full .tbt binary reader/writer, debug dumper, SMF MIDI & TXT export
│   ├── midi.rs            # Threaded midir + persistent rSynth Named Pipe (Direct Link) playback & preview
│   ├── theme.rs           # Themes (\themes\*.json w/ fonts & horizontal padding), tunings & options
│   ├── editor.rs          # Undo/Redo, 1-space & cross-track selection, pitch move, bar dup, chords
│   └── ui/
│       ├── mod.rs         # Merged title/menu bar, Phosphor toolbar, discrete zoom, shortcuts
│       ├── canvas.rs      # Centered beat ticks, compact ATR spacing, track header M/S, drag selection
│       └── dialogs.rs     # Track Props (Ch 10 Drum Kits), unified Track FX, 2-pane Options & About
├── RSYNTH_DIRECT_LINK.md  # Named pipe MIDI protocol & Rust server implementation guide for rSynth
├── build.rs
└── Cargo.toml
```

User data is stored in `%APPDATA%\rabit\`:
- `options.json` — general editor & MIDI settings (set `"debug": true` to dump `.tbt` binary diagnostics to `debug\` on Open & Save)
- `themes\*.json` — individual shareable color theme files
- `tuning\*.json` — saved custom & default tuning presets per instrument kind

## Build & Run on Windows

```powershell
cd C:\projects\rabit
cargo run --release
```

For fast debug builds during testing:

```powershell
cargo run
```
