<p align="center">
  <img src="https://raw.githubusercontent.com/Roph/Rabit/refs/heads/main/assets/logo.png" width="280px" alt="Rabit Logo" />
</p>

# Rabit v1.2.5 - [Download latest](https://github.com/Roph/Rabit/releases/latest)

**Rabit** is a modern guitar tab editor/player, inspired by and with full [TabIt](https://www.tabit.net/) compatibility. It adds the features I always wanted from TabIt like automatic slide/fade effect creation (SuperTabit), intelligent MIDI import with auto string/fret placement, and a tabbed UI.

<p align="center"><img width="1634" height="1032" alt="image" src="https://github.com/user-attachments/assets/7c5d32fa-605a-45f0-b45b-4163a689e083" />
</p>



---

## Main Features

- **Full TabIt (`.tbt`) Compatibility** - Reads and writes `.tbt` files that remain compatible with the original TabIt.
- **Extended Features** - Rabit supports [additional features](https://github.com/Roph/Rabit/wiki/Rabit-Extended-Data) in your songs like Track titles, sections, track color hints and even new effects like changing a track's volume over time.
- **MIDI import** - Import regular MIDI files, either as a whole new song or pick and choose tracks from a MIDI to add to your existing Rabit song - either replacing tracks, adding as new ones, or even appending in-place.

<p align="center"><img width="548" height="483" alt="image" src="https://github.com/user-attachments/assets/ad4429ef-080a-4581-b5bb-cf4fe652e1c9" /></p>


- **Scarily Smart Tab writing algorithm** - Rabit will scan your imported midi and try to write the most faithful guitarist finger and fret-accurate tab from its notes for you. If you don't care about it being playable IRL and just want the raw notes or to write MIDI songs, you can go with looser restrictions that near-guarantee successful input.

  Either way, the algorithm can be customised to prefer your own custom guitar tunings, try detecting muted strings, automatically close notes to match input durations, and even detect and write Alternate Time Regions for you. If a note is ever dropped or breaks fret boundaries, you are told where and why.
- **Smart Cross-Track Copy & Paste** - When pasting between tracks with different string counts or tunings, Rabit offers to run the same algorithm on your notes to preserve sounding pitches, or just replicate TabIt's raw paste behaviour.
- **Clever Tuning** - Adjust a track's tuning without having to redo your notes. You may instantly auto-transpose (if possible), or trigger the same rewriting algorithm to preserve your work.
- **Fade/Slide Controller Automation** - SuperTabit, right inside Rabit! Smoothly write a range of Volume, Pan, Modulation, Reverb, Chorus, Pitch Bend markers along with Rabit's extended Track Volume and Expression effects across a selection. *But additionally*, you can increase the resolution (places an alternate time region and fills it) and choose a plain linear or a logarithmic accelerating or decelerating curve. So, so much time saved ♥
- **Tabbed UI** - Open many songs at once, inspect another tab while a different one plays, cross-song copy paste etc.
- **Extra info, but less info, or more info?** - Tracks receive sticky headers that scroll with you; no more scrolling back to the beginning or checking properties to remember what's what. Tracks can also be individually soloed or muted. Hide the top/bottom text lines to save space, or collapse tracks entirely to fit more useful tracks on screen. With Rabit's extended features, tracks can have their own titles and colour hints, and these can even be updated mid-song. Zoom is also supported, as is customisable horizontal padding. 
- **Direct rSynth Audio & MIDI Playback** - Standard MIDI output a la TabIt, but if you also use [my free rSynth synthesizer](https://github.com/Roph/rSynth), the two apps can connect to each other directly and negate the need for installing a virtual MIDI device when you want fancier samples.

## More Screenshots
<p align="center">


Some sample .tbt songs are embedded to get you started:
<br><img width="542" height="422" alt="image" src="https://github.com/user-attachments/assets/dec0ee79-e2d6-4ba6-9d93-d6de8ba1eba8" />


Remap notes for pastes between incompatible tracks:
<br><img width="481" height="149" alt="image" src="https://github.com/user-attachments/assets/381bb281-04e3-4519-841f-13eb71fca639" />


Alternate Time Regions display their ratios right on tracks:
<br><img width="925" height="235" alt="image" src="https://github.com/user-attachments/assets/54fd79c4-388b-4926-839b-a09a20d503f0" />


Track effects all show at once:
<br><img width="751" height="543" alt="image" src="https://github.com/user-attachments/assets/9f600853-7cdf-4bfe-a280-8c8b0566cd9b" />


Extended Metadata too:
<br><img width="546" height="604" alt="image" src="https://github.com/user-attachments/assets/489c58ae-9aec-4a13-9075-f011f6f882ff" />


Full theme support, in a shareable format:
<br><img width="549" height="483" alt="image" src="https://github.com/user-attachments/assets/053d8375-4158-4379-a263-1cfc9cc477f6" />


Yes, a blinding TabIt inspired theme is included...
<br><img width="1627" height="1032" alt="image" src="https://github.com/user-attachments/assets/1e0279f2-2189-4986-9ab8-bb17871da1f9" />


SuperTabit, built in and enhanced.
<br><img width="472" height="363" alt="image" src="https://github.com/user-attachments/assets/f8ca2248-fde7-4767-b1e4-a887ccb926fa" />



[Connect directly with rSynth](https://github.com/Roph/rSynth) for MIDI driver/device-free fancier playback:
<br><img width="2301" height="700" alt="image" src="https://github.com/user-attachments/assets/44c93c3f-5662-4464-b270-170097c41aca" />
</p>

*On Windows, you will receive a Windows Smartscreen warning - just choose "Run Anyway" - this happens because Rabit is new, unsigned and unknown - just like an indie band. It does not connect to the internet, and only writes to its own config and files you tell it to save.*

---

## Build & Run on Windows

### Prerequisites
- [Rust & Cargo](https://rustup.rs/) (2021 edition, MSVC toolchain recommended on Windows)

### Compiling

```powershell
git clone https://github.com/roph/rabit.git
cd rabit
cargo run --release
```

For quick debug iterations (though it compiles for release in like 15s anyway):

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
├── RBT_EXTENDED_SPEC.md   # Draft spec for .tbt comment-embedded extended data
├── rbt_ext.js             # JavaScript reference encoder/decoder for .tbt extensions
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
