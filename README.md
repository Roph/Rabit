# Rabit

Modern native Windows guitar tablature editor and MIDI player built in Rust with `egui`/`eframe`, maintaining full `.tbt` (TabIt) read/write and MIDI parity while adding modern editing ergonomics.

## Folder Layout (`C:\projects\rabit`)

```text
rabit/
├── assets/
│   ├── logo.ico
│   └── logo.png
├── src/
│   ├── main.rs        # Native window entry point & icon loader
│   ├── model.rs       # Song, Track, BarLine, Effects, Presets, Chord/Scale helpers
│   ├── tbt.rs         # Full .tbt binary reader (0x68..0x72), v0x72 writer, SMF MIDI & TXT export
│   ├── midi.rs        # Native Windows MIDI output (midir) & real-time playback scheduler
│   ├── theme.rs       # rSynth-inspired Dark theme, custom color/font schemes, options persistence
│   ├── editor.rs      # Multi-level Undo/Redo, drag/click selection, bar duplication, chords/scales
│   └── ui/
│       ├── mod.rs     # App shell, menu bar, toolbar, status bar, keyboard & zoom handling
│       ├── canvas.rs  # High-DPI tablature painter, ruler, sticky tuning gutter, tooltips
│       └── dialogs.rs # Track Properties, Track Effects, Tempo/Tap Tempo, Options, Chord/Scale
├── build.rs
└── Cargo.toml
```

## Build & Run on Windows

```powershell
cd C:\projects\rabit
cargo run --release
```

For fast debug builds during testing:

```powershell
cargo run
```
