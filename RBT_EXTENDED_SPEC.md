# `.tbt` Extended Data Format Specification (`<?rbt ... ?>` — Draft v1)

**Status:** Draft Specification (`v = 1`)  
**Reference Implementation:** [`rbt_ext.js`](rbt_ext.js) (Browser & Node.js)

This specification defines a backwards-compatible way for **Rabit** and third-party `.tbt` editors/players to store extended metadata, custom track names and colours, section markers, true MIDI CC7/CC11 volume automation, and structural integrity checks inside standard TabIt (`.tbt`) files—without altering the `.tbt` binary format or breaking compatibility with original TabIt.

---

## Part 1 — Overview & Design Philosophy

### 1.1 Why Store Extended Data in the Song Comments Field?

Original TabIt and existing `.tbt` parsers stop reading once their known compressed metadata and track streams end, or reject modified header bytes via CRC-32 and strict version checks. However, `.tbt` files already include a **Comments** string inside Song Information that:
- Is ignored by audio/playback engines in TabIt and other `.tbt` readers,
- Survives open → save round-trips in TabIt untouched, and
- Has generous capacity (up to 65,535 bytes uncompressed, compressed with zlib on disk).

By placing a tagged data block at the bottom of the **Comments** field, any `.tbt` reader continues to open, play, edit, and save the file normally, while aware applications (such as Rabit or web-based `.tbt` players) can detect and unlock the richer data.

### 1.2 User Experience & Visual Layout

In a raw `.tbt` Comments dialog (like original TabIt), the extended block is tucked below blank lines so casual readers only see the author's normal song notes:

```text
Tabbed by Alice. Tune down 1/2 step!
[28 blank lines pushing extended data out of default view]
<?rbt - Rabit extended data - please do not edit
{
  "v": 1,
  ...
}
?>
```

- **Opening Tag:** `<?rbt - Rabit extended data - please do not edit`
- **Closing Tag:** `?>` (on its own line)
- **Aware Clients (Rabit & Web Apps):** Automatically parse the `<?rbt ... ?>` block on load, strip it (along with the separator blank lines) from the editable **Comments** box so the user never sees raw JSON, and silently re-append it when saving.
- **Unaware Clients (Original TabIt):** Show normal comments at the top; extended data sits below the fold with a clear notice not to edit it manually.

### 1.3 What Features Draft v1 Supports

1. **Extended Song Metadata (`meta`):**
   Fields missing from native `.tbt` headers: release `year`, `genre`, `url`, `copyright`, `bpm_decimal` (for fractional tempos like `128.5` BPM where `.tbt` only stores integers), and extended `notes`.
2. **External Edit / Structure Change Detection (`integrity`):**
   If someone opens a Rabit-extended `.tbt` file in original TabIt, inserts or deletes bars or tracks, and saves it, TabIt preserves the `comment` field verbatim—meaning space indices inside `<?rbt` could point to shifted bars. The `integrity` fingerprint lets aware clients detect structural edits and warn the user instead of silently misaligning CC7 curves or section headers.
3. **Custom Song Sections / Rehearsal Marks (`sections`):**
   Named markers (e.g., `"Intro"`, `"Verse 1"`, `"Chorus"`, `"Guitar Solo"`) anchored at space positions along the timeline, with optional accent colours.
4. **Custom Track Properties (`tracks`):**
   - **Real Track Titles (`title`, `subtitle`):** Override the default GM instrument label (e.g., `"Lead Guitar (Strat)"` instead of `"30 - Overdriven Guitar"`).
   - **Track Colours (`color`):** Hex accent colour (`#RRGGBB`) for sticky track headers, mixers, and visual distinction.
   - **Capo (`capo`):** Visual capo fret (`0–24`) without altering `.tbt` playback pitches.
   - **True Initial MIDI Channel Volume (`initial_cc7`) & Expression (`initial_cc11`):** Independent of TabIt's velocity-based track volume (`0–127`).
   - **UI View Hints (`ui`):** Optional non-destructive state such as `collapsed` and `hide_text`.
5. **Mid-Song Extended Track Automation (`tracks[i].cc7`, `cc11`, `titles`, `colors`):**
   - **True MIDI CC7 Volume Automation:** Smooth fades or sudden level shifts using real MIDI CC7 (`0–127`), leaving individual note velocities intact.
   - **MIDI CC11 Expression Automation:** Dynamic swells on top of the track's CC7 mix level.
   - **Mid-Song Track Title & Colour Changes:** Rename or re-tint a track dynamically as the song progresses (e.g., `"Clean Intro"` → `"Heavy Riff"` → `"Solo"`).

---

## Part 2 — Developer Specification

### 2.1 `.tbt` Binary Constraints (CRITICAL)

Implementers MUST account for how `.tbt` stores the `comment` string:

| Constraint | Detail & Requirement |
| :--- | :--- |
| **Hard Size Limit (`65,535` bytes)** | `.tbt` v0x6B+ writes `comment` as a 2-byte unsigned Pascal string (`u16` byte length + payload) before zlib compression. Anything past **65,535 bytes** is truncated, which would sever the closing `?>`. Total encoded `comment` length (user comments + padding + `<?rbt ... ?>`) **MUST NOT exceed 65,535 bytes**. |
| **ASCII / Latin-1 Only (`0..=255`)** | `.tbt` strings are single-byte encoded (characters `> U+00FF` typically become `?`). Therefore, the entire `<?rbt ... ?>` block **MUST be strict 7-bit printable ASCII** (`0x20..=0x7E`, plus `\r`, `\n`, `\t`). All non-ASCII Unicode characters inside JSON strings **MUST** be escaped using `\uXXXX` (and surrogate pairs for characters above `U+FFFF`, e.g., `🎸` → `\uD83C\uDFB8`). |
| **`?>` Sequence Escaping** | Inside JSON string values, any `>` (or at minimum the `>` in `?>`) **MUST** be escaped as `\u003e` so literal `?>` inside a URL, comment, or track title cannot prematurely terminate the block. |
| **Line Endings (`\r\n` vs `\n`)** | Windows `.tbt` editors (including TabIt's `CEdit`) convert line breaks to CRLF (`\r\n`). Writers SHOULD emit `\r\n` inside `comment`. Parsers **MUST** accept `\r\n`, `\n`, or `\r` identically. |

---

### 2.2 Framing, Padding & Parsing Rules

#### Opening & Closing Delimiters
- **Opening Tag Line:** Must match exact prefix:
  ```text
  <?rbt - Rabit extended data - please do not edit
  ```
- **Payload:** Valid RFC 8259 JSON object starting on the line immediately following the opening tag.
- **Closing Tag:** `?>` appearing outside JSON strings (and by rule §2.1, never inside JSON strings either). Standard output puts `?>` on its own line immediately after the JSON closing `}`.

#### Whitespace Padding Algorithm (Recommended: 28 Blank Lines)
To push the block off-screen in TabIt while keeping user comments clean:

**Decoding (`extract`):**
1. Normalize `\r\n` and `\r` to `\n` for scanning.
2. Locate the first occurrence of `<?rbt - Rabit extended data - please do not edit` (ideally at the start of a line or preceded only by whitespace). If not present, return `userComment = rawComment` and `data = null`.
3. Locate the closing `?>` after the opening tag. If missing or malformed, do **not** crash file loading; surface a non-fatal warning and preserve raw text or recover cleanly.
4. To preserve intentional blank lines in normal comments while hiding Rabit's padding cleanly:
   - Writers insert **28 blank lines** (`"\r\n".repeat(29)` after non-empty user comments, or `"\r\n".repeat(28)` if user comments are empty).
   - Readers trim trailing whitespace lines right before the opening tag (or strip up to 29 trailing newlines) to recover `userComment`.
5. Parse the JSON substring between the opening line and `?>`.

**Encoding (`embed`):**
1. Strip any existing `<?rbt ... ?>` block from `userComment` first (to guarantee idempotency).
2. Serialize the extended data object to JSON, trying **pretty-printed** (2-space indent) first.
3. Escape non-ASCII characters to `\uXXXX` and `?>` to `?\u003e`, and normalize newlines to `\r\n`.
4. Assemble:
   ```text
   <trimmedUserComment> + ("\r\n" * 29 if non-empty else "\r\n" * 28) + OPEN_TAG + "\r\n" + json + "\r\n" + CLOSE_TAG
   ```
5. Measure final UTF-8 byte length (since the block is pure ASCII, 1 char = 1 byte inside `<?rbt ... ?>`, while `userComment` uses Latin-1/ASCII byte length).
6. If total length exceeds **65,535 bytes**:
   - Retry serializing JSON in **compact mode** (`JSON.stringify` with no indentation/newlines) and fewer padding lines (minimum `1` blank line if still tight).
   - If still `> 65,535` bytes, fail cleanly or warn the caller instead of silently truncating `?>`.

---

### 2.3 JSON Schema (`v: 1`)

```jsonc
{
  "v": 1,
  "integrity": {
    "tracks": 3,
    "spaces": 256,
    "bars": 16,
    "bar_hash": "fnv1a:3a7f91c2"
  },
  "meta": {
    "year": 2026,
    "genre": "Progressive Rock",
    "url": "https://example.com/tabs/demo",
    "copyright": "CC BY-NC 4.0",
    "bpm_decimal": 124.5,
    "notes": "Recorded with bridge humbucker"
  },
  "sections": [
    { "space": 0, "name": "Intro", "color": "#4ECDC4" },
    { "space": 64, "name": "Verse 1", "color": "#5B8DEF" },
    { "space": 128, "name": "Chorus", "color": "#FF6B6B" }
  ],
  "tracks": {
    "0": {
      "title": "Lead Guitar (Strat)",
      "subtitle": "Bridge Pickup",
      "color": "#FF6B35",
      "capo": 2,
      "initial_cc7": 108,
      "initial_cc11": 127,
      "ui": {
        "collapsed": false,
        "hide_text": false
      },
      "cc7": [
        [0, 108],
        [64, 92],
        [128, 120]
      ],
      "cc11": [
        [120, 64],
        [128, 127]
      ],
      "titles": [
        [0, "Clean Intro"],
        [128, "Overdriven Chorus"]
      ],
      "colors": [
        [128, "#FF3B30"]
      ]
    }
  }
}
```

#### Field Reference

##### Top-Level Object
| Key | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `v` | `integer` | **Yes** | Schema version. Must be `1` for this spec. |
| `integrity` | `object` | No | Structural fingerprint used to detect edits made in unaware `.tbt` editors. |
| `meta` | `object` | No | Extended song metadata. |
| `sections` | `array` | No | Song-wide section / rehearsal markers sorted by `space`. |
| `tracks` | `object` | No | Sparse map keyed by **0-based track index string** (`"0"`, `"1"`, ...). |

##### `integrity` Object (Change Detection)
| Key | Type | Description |
| :--- | :--- | :--- |
| `tracks` | `integer` | Number of tracks (`song.tracks.len()`) at save time. |
| `spaces` | `integer` | Number of plain spaces (`song.plain_space_count`) at save time. |
| `bars` | `integer` | Number of bar lines (`song.bar_lines.len()`) at save time. |
| `bar_hash` | `string` | `"fnv1a:<8-lowercase-hex>"` deterministic 32-bit FNV-1a digest over the song's bar layout. |

**Deterministic `bar_hash` Algorithm (32-bit FNV-1a):**
Feed unsigned 32-bit little-endian integers (`u32`, 4 bytes each) in exact order into standard FNV-1a (`offset = 0x811c9dc5`, `prime = 0x01000193`):
1. `trackCount` (`u32`)
2. `plainSpaceCount` (`u32`)
3. `sortedBarSpaces.length` (`u32`)
4. For each sorted bar position `p` in `sortedBarSpaces`: `p` (`u32`)

Format as `"fnv1a:" + hash.toString(16).padStart(8, "0")`.

**Verification Outcome:**
- **`match`**: `tracks`, `spaces`, `bars`, and `bar_hash` all match → extended timeline events align reliably.
- **`modified`**: Any value differs → the `.tbt` was likely edited in original TabIt or another unaware editor. Clients should warn the user that space-indexed sections/CC7/title changes may have shifted, and clamp out-of-range `space` indices instead of crashing.
- **`missing`**: `integrity` was omitted (e.g., hand-authored JSON) → apply safely with bounds clamping.

##### `meta` Object
All keys optional:
- `year` (`integer`, e.g. `1991` or `2026`, or `string` if non-numeric era)
- `genre` (`string`)
- `url` (`string`)
- `copyright` (`string`)
- `bpm_decimal` (`number`, e.g. `124.5`; valid range `20.0..=500.0`; overrides integer header tempo when present for sub-BPM playback accuracy)
- `notes` (`string`)

##### `sections[]` Items
Each item represents a song-wide marker at a global **0-based plain-space index** (`space`):
- `space` (`integer`, `>= 0`): Plain-space position along the timeline (same coordinate space as `.tbt` `bar_lines` and `Track.spaces`).
- `name` (`string`): Section label (e.g., `"Verse 1"`, `"Solo"`).
- `color` (`string`, optional): `#RRGGBB` hex colour.

##### `tracks["<index>"]` Object
Keyed by 0-based track index as a JSON string (`"0"`, `"1"`, ...). Tracks without extensions should be omitted.
- `title` (`string`, optional): Base track title. Unset/empty falls back to the `.tbt` GM instrument name.
- `subtitle` (`string`, optional): Secondary descriptor (e.g., `"Clean"`, `"Capo 2"`, `"Double-tracked"`).
- `color` (`string`, optional): `#RRGGBB` hex track accent colour.
- `capo` (`integer`, optional): `0..=24` visual capo fret offset.
- `initial_cc7` (`integer`, optional): `0..=127` initial MIDI CC7 Channel Volume sent at song start / reset.
- `initial_cc11` (`integer`, optional): `0..=127` initial MIDI CC11 Expression sent at song start / reset.
- `ui` (`object`, optional): `{ collapsed?: boolean, hide_text?: boolean }`.
- `cc7` (`array<[integer, integer]>`, optional): List of `[space, value]` tuples (`value` clamped `0..=127`), sorted ascending by `space`. Emits MIDI `Control Change #7` (`0xB0 | ch, 0x07, value`) when playback reaches `space`.
- `cc11` (`array<[integer, integer]>`, optional): List of `[space, value]` tuples (`value` clamped `0..=127`), sorted ascending by `space`. Emits MIDI `Control Change #11` (`0xB0 | ch, 0x0B, value`).
- `titles` (`array<[integer, string]>`, optional): List of `[space, newTitle]` tuples, sorted ascending by `space`. Updates the displayed track title during playback/navigation from `space` onward until superseded or reset. (Using `""` reverts to the base `title` or GM instrument name.)
- `colors` (`array<[integer, string]>`, optional): List of `[space, "#RRGGBB"]` tuples, sorted ascending by `space`. Updates the displayed track colour from `space` onward.

---

### 2.4 Forward Compatibility & Extensibility Rules

1. **Ignore Unknown Keys on Read:** Readers MUST ignore unrecognized top-level, `meta`, `section`, `track`, or `ui` keys without erroring.
2. **Preserve Unknown Keys When Possible:** Editors that inspect and re-save a file loaded from a newer version SHOULD retain unknown JSON keys in a pass-through map so opening/saving in an older Rabit release does not strip fields added by a newer version.
3. **Version Check (`v`):**
   - If `v === 1`: Parse normally.
   - If `v > 1`: Attempt best-effort parsing of known `v: 1` fields and surface a gentle warning that the file uses a newer `<?rbt` version.
4. **Coordinate Clamping:** Always clamp event `space` indices to `0..plain_space_count` and MIDI CC values to `0..127` on playback/render.
5. **Timeline Mutations Inside Aware Editors:** When an aware editor (like Rabit) inserts/deletes spaces or bars, or reorders/deletes tracks, it MUST shift `sections[].space`, `tracks[k].cc7`, `cc11`, `titles`, `colors`, remap `tracks` keys, and recompute `integrity` before saving.
