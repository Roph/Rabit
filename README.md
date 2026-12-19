<p align="center">
  <img src="https://raw.githubusercontent.com/Roph/Rabit/refs/heads/main/assets/logo.png" width="280px" alt="Rabit Logo" />
</p>

# Rabit v1.2.2 - [Download latest](https://github.com/Roph/Rabit/releases/latest)

**Rabit** is a modern guitar tab editor/player, inspired by and with full [TabIt](https://www.tabit.net/) compatibility. It adds the features I always wanted from TabIt like automatic slide/fade effect creation (SuperTabit), intelligent MIDI import with auto string/fret placement, and a tabbed UI.

<p align="center"><img width="1206" height="865" alt="image" src="https://github.com/user-attachments/assets/d19f2552-c3f2-4fe6-929b-2ef44503f295" /></p>



---

## Main Features

- **Full TabIt (`.tbt`) Compatibility** - Reads and writes `.tbt` files that remain compatible with the original TabIt.
- **Extended Features** - Rabit supports [additional features](https://github.com/Roph/Rabit/wiki/Rabit-Extended-Data) in your songs like Track titles, sections, track color hints and even new effects like changing a track's volume over time.
- **MIDI import** - Import regular MIDI files, either as a whole new song or pick and choose tracks from a MIDI to add to your existing Rabit song - either replacing tracks, adding as new ones, or even appending in-place.

<p align="center"><img width="553" height="443" alt="image" src="https://github.com/user-attachments/assets/b455583f-7ddf-4f10-a289-66fe063ad32a" /></p>


- **Scarily Smart Tab writing algorithm** - Rabit will scan your imported midi and try to write the most faithful guitarist finger and fret-accurate tab from its notes for you. If you don't care about it being playable IRL and just want the raw notes or to write MIDI songs, you can go with looser restrictions that near-guarantee successful input.

  Either way, the algorithm can be customised to prefer your own custom guitar tunings, try detecting muted strings, automatically close notes to match input durations, and even detect and write Alternate Time Regions for you. If a note is ever dropped or breaks fret boundaries, you are told where and why.
- **Smart Cross-Track Copy & Paste** - When pasting between tracks with different string counts or tunings, Rabit offers to run the same algorithm on your notes to preserve sounding pitches, or just replicate TabIt's raw paste behaviour.
- **Clever Tuning** - Adjust a track's tuning without having to redo your notes. You may instantly auto-transpose (if possible), or trigger the same rewriting algorithm to preserve your work.
- **Fade/Slide Controller Automation** - SuperTabit, right inside Rabit! Smoothly write a range of Volume, Pan, Modulation, Reverb, Chorus, Pitch Bend markers along with Rabit's extended Track Volume and Expression effects across a selection. *But additionally*, you can increase the resolution (places an alternate time region and fills it) and choose a plain linear or a logarithmic accelerating or decelerating curve. So, so much time saved ♥
- **Tabbed UI** - Open many song at once, inspect another tab while a different one plays, cross-song copy paste etc.
- **Extra info, but less info, or more info?** - Tracks receive sticky headers that scroll with you; no more scrolling back to the beginning or checking properties to remember what's what. Tracks can also be individually soloed or muted. Hide the top/bottom text lines to save space, or collapse tracks entirely to fit more useful tracks on screen. With Rabit's extended features, tracks can have their own titles and colour hints, and these can even be updated mid-song. Zoom is also supported, as is customisable horizontal padding. 
- **Direct rSynth Audio & MIDI Playback** - Standard MIDI output a la TabIt, but if you also use [my free rSynth synthesizer](https://github.com/Roph/rSynth), the two apps can connect to each other directly and negate the need for installing a virtual MIDI device when you want fancier samples.

## More Screenshots
<p align="center">


Some sample .tbt songs are embedded to get you started:
<br><img width="551" height="468" alt="image" src="https://github.com/user-attachments/assets/6523196b-8032-48d8-ac6f-fd989398e645" />

Remap notes for pastes between incompatible tracks:
<br><img width="459" height="133" alt="image" src="https://github.com/user-attachments/assets/fdb60ddb-dede-4e94-88c5-7fe801473317" />

Alternate Time Regions display their ratios right on tracks:
<br><img width="343" height="148" alt="alternate-time-region" src="https://github.com/user-attachments/assets/71f1fd95-52b4-4bfe-a5a4-c6cd59633fdb" />

Track effects all show at once:
<br><img width="711" height="416" alt="image" src="https://github.com/user-attachments/assets/20f8b749-4e6a-415d-826d-05a03a53baa8" />

Extended Metadata too:
<br><img width="493" height="597" alt="image" src="https://github.com/user-attachments/assets/ac035dff-fc9c-4763-94ec-4b88aac58f0a" />

Full theme support, in a shareable format:
<br><img width="835" height="494" alt="options-themes-songs" src="https://github.com/user-attachments/assets/238155b6-4426-46fc-9593-4e0dc0ddc347" />

Yes, a blinding TabIt inspired theme is included...
<br><img width="608" height="245" alt="multi-tab-bar" src="https://github.com/user-attachments/assets/187b6951-f7f0-463a-92ac-804811b2dcf1" />

SuperTabit, built in and enhanced.
<br><img width="480" height="329" alt="image" src="https://github.com/user-attachments/assets/1a9abb88-6a02-4a77-98de-cccbed4d2ca3" />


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
