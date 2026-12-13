# Rabit v0.4

Modern native Windows guitar tablature editor and MIDI player built in Rust with `egui`/`eframe` and `egui-phosphor`, maintaining full `.tbt` (TabIt) read/write and MIDI parity while adding modern editing ergonomics.

## Folder Layout (`C:\projects\rabit`)

```text
rabit/
├── assets/
│   ├── logo.ico
│   └── logo.png       # Embedded at compile time via build.rs (plus runtime fallback)
├── src/
│   ├── main.rs        # Borderless native window entry point, app_id, & embedded icon loader
│   ├── model.rs       # Song, Track, BarLine, ATR fractional positions, Note formatting, Presets
│   ├── tbt.rs         # Full .tbt binary reader/writer, debug dumper, SMF MIDI & TXT export
│   ├── midi.rs        # Threaded midir playback with fractional ATR timing & mid-song effects catch-up
│   ├── theme.rs       # Themes (%APPDATA%\rabit\themes\*.json), tunings (\tuning\*.json), options
│   ├── editor.rs      # Multi-level Undo/Redo, drag selection, ATR resizing, bar dup, chords/scales
│   └── ui/
│       ├── mod.rs     # Merged title/menu bar, icon-only Phosphor toolbar, status bar note & zoom
│       ├── canvas.rs  # Dynamic ATR spacing, note tooltips, right-click track menu, auto-scroll
│       └── dialogs.rs # Track Props/Tuning Presets, Track FX, Tempo, Themes & Options, Export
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
