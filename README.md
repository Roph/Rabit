# Rabit v0.5

Modern native Windows guitar tablature editor and MIDI player built in Rust with `egui`/`eframe` and `egui-phosphor`, maintaining full `.tbt` (TabIt) read/write and MIDI parity while adding modern editing ergonomics and direct named-pipe MIDI streaming to **rSynth**.

## Folder Layout (`C:\projects\rabit`)

```text
rabit/
├── assets/
│   ├── logo.ico
│   └── logo.png           # Embedded at compile time via build.rs (plus runtime fallback)
├── src/
│   ├── main.rs            # Borderless native window entry point, app_id, & embedded icon loader
│   ├── model.rs           # Song, Track, BarLine, ATR fractional positions, Note formatting, Presets
│   ├── tbt.rs             # Full .tbt binary reader/writer, debug dumper, SMF MIDI & TXT export
│   ├── midi.rs            # Threaded midir + rSynth Named Pipe (Direct Link) playback & preview
│   ├── pipe_link.rs       # Direct Link protocol: packet framing, decoder & reference named-pipe server (std only)
│   ├── theme.rs           # Themes (\themes\*.json), tunings (\tuning\*.json), recent files & options
│   ├── editor.rs          # Undo/Redo, 1-space & cross-track selection, pitch move, bar dup, chords
│   ├── bin/
│   │   └── mock-rsynth-pipe.rs  # Standalone harness: acts as rSynth to validate Rabit's pipe output
│   └── ui/
│       ├── mod.rs         # Merged title/menu bar, Phosphor toolbar, recent files, exit confirmation
│       ├── canvas.rs      # Dynamic ATR spacing, tooltips, Phosphor M/S gutter icons, drag slice
│       └── dialogs.rs     # Track Props (Main/Tuning/Playback), Track FX, Tempo, Options, Exit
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

## Testing the rSynth Direct Link

The "Direct Link" streams MIDI to rSynth over the Windows named pipe `\\.\pipe\rsynth-midi`
(spec & rSynth implementation guide: `RSYNTH_DIRECT_LINK.md`). To exercise it without rSynth:

```powershell
# Terminal 1 — mock rSynth server; logs every MIDI message Rabit sends:
cargo run --bin mock-rsynth-pipe

# Terminal 2 — Rabit, with "rSynth (Direct Link)" selected as the MIDI output:
cargo run
```

Protocol & re-framing tests (run anywhere, no GUI/audio deps):

```powershell
cargo test pipe_link
```

This covers packet framing, decoding across split/coalesced reads, violation resync, and an
end-to-end round-trip against a real server — a Unix domain socket on dev hosts, and a real
Windows named pipe (on a scratch `rsynth-midi-selftest-<pid>` name) under `cargo test`.
