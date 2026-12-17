/**
 * rbt_ext.js — Reference Encoder / Decoder for the `.tbt` Extended Data Spec (Draft v1)
 * ====================================================================================
 * Zero-dependency ES Module compatible with modern browsers (<script type="module">),
 * Vite / React / Next.js (`import RbtExt, { extract, embed } from "./rbt_ext.js"`), and Node.js.
 *
 * Implements the `<?rbt ... ?>` song-comment extension block defined in `RBT_EXTENDED_SPEC.md`:
 *   - Safe extraction & removal of `<?rbt ... ?>` + hidden newline padding from `.tbt` comments
 *   - Strict 7-bit ASCII escaping (\uXXXX, surrogate pairs) & `?>` escaping (?\u003e)
 *   - Automatic 65,535-byte (.tbt Pascal2 u16 limit) size enforcement with compact-JSON fallback
 *   - Deterministic FNV-1a structural integrity hashing to detect edits made in unaware editors
 *   - Playback / timeline query helpers for sections, CC7, CC11, track titles, and track colours
 *
 * ------------------------------------------------------------------------------------
 * SAMPLE / EXAMPLE `.tbt` COMMENT PAYLOAD (formatted as stored inside `.tbt` metadata)
 * ------------------------------------------------------------------------------------
 *
 *   Tabbed by Alice. Tune down 1/2 step!
 *   (... 28 blank lines pushing the block below original TabIt's fold ...)
 *   <?rbt - Rabit extended data - please do not edit
 *   {
 *     "v": 1,
 *     "integrity": {
 *       "tracks": 3,
 *       "spaces": 256,
 *       "bars": 16,
 *       "bar_hash": "fnv1a:3a7f91c2"
 *     },
 *     "meta": {
 *       "year": 2026,
 *       "genre": "Progressive Rock",
 *       "url": "https://example.com/tabs/demo",
 *       "copyright": "CC BY-NC 4.0",
 *       "bpm_decimal": 124.5,
 *       "notes": "Bridge pickup for verses; neck pickup for solo \u266A"
 *     },
 *     "sections": [
 *       { "space": 0, "name": "Intro", "color": "#4ECDC4" },
 *       { "space": 64, "name": "Verse 1", "color": "#5B8DEF" },
 *       { "space": 128, "name": "Chorus", "color": "#FF6B6B" },
 *       { "space": 192, "name": "Guitar Solo", "color": "#F7B801" }
 *     ],
 *     "tracks": {
 *       "0": {
 *         "title": "Lead Guitar (Strat)",
 *         "subtitle": "Standard E",
 *         "color": "#FF6B35",
 *         "capo": 0,
 *         "initial_cc7": 108,
 *         "initial_cc11": 127,
 *         "ui": { "collapsed": false, "hide_text": false },
 *         "cc7": [[0, 108], [64, 92], [128, 120]],
 *         "cc11": [[120, 72], [128, 127]],
 *         "titles": [[0, "Clean Intro"], [128, "Overdriven Chorus"], [192, "Lead Solo"]],
 *         "colors": [[192, "#FF3B30"]]
 *       },
 *       "1": {
 *         "title": "Fingerstyle Bass",
 *         "color": "#3A86FF",
 *         "initial_cc7": 112
 *       },
 *       "2": {
 *         "title": "Kit Drums",
 *         "color": "#8338EC",
 *         "initial_cc7": 115
 *       }
 *     }
 *   }
 *   ?>
 *
 * ------------------------------------------------------------------------------------
 * QUICK USAGE EXAMPLE
 * ------------------------------------------------------------------------------------
 *   // Decoding when opening a .tbt file:
 *   const parsed = RbtExt.extract(tbtSong.metadata.comment);
 *   // parsed.userComment -> clean string for the editable Comments UI box
 *   // parsed.data        -> normalized object (or null if no <?rbt block present)
 *
 *   // Checking whether TabIt or another editor altered bars/tracks externally:
 *   const check = RbtExt.verifyIntegrity(parsed.data, {
 *     trackCount: tbtSong.tracks.length,
 *     spaceCount: tbtSong.plainSpaceCount,
 *     barSpaces: [0, 16, 32, 48]
 *   });
 *
 *   // Querying active track state at playhead space 140:
 *   const state = RbtExt.resolveTrackStateAtSpace(parsed.data, 0, 140, "30 - Overdriven Guitar");
 *   // -> { title: "Overdriven Chorus", color: "#FF6B35", cc7: 120, cc11: 127, capo: 0 }
 *
 *   // Encoding back into a .tbt comment string on save:
 *   const commentForTbt = RbtExt.embed(parsed.userComment, parsed.data, {
 *     songStructure: { trackCount: 3, spaceCount: 256, barSpaces: [0, 16, 32, 48] }
 *   });
 */

export const SPEC_VERSION = 1;
  const OPEN_TAG = "<?rbt - Rabit extended data - please do not edit";
  const CLOSE_TAG = "?>";
  const DEFAULT_PADDING_LINES = 28;
  const MAX_COMMENT_BYTES = 65535;
  const HEX_COLOR_RE = /^#[0-9A-Fa-f]{6}$/;

  /**
   * Computes the deterministic 32-bit FNV-1a structural hash specified by RBT_EXTENDED_SPEC.
   * Inputs: { trackCount, spaceCount, barSpaces: number[] }
   */
  function computeIntegrity(songStructure) {
    const tracks = toNonNegInt(songStructure && songStructure.trackCount, 0);
    const spaces = toNonNegInt(songStructure && songStructure.spaceCount, 0);
    const rawBars = Array.isArray(songStructure && songStructure.barSpaces)
      ? songStructure.barSpaces
      : [];
    const sortedBars = rawBars
      .map((n) => toNonNegInt(n, 0))
      .sort((a, b) => a - b);

    let hash = 0x811c9dc5;
    const feedU32 = (val) => {
      const u = val >>> 0;
      for (let shift = 0; shift < 32; shift += 8) {
        hash ^= (u >>> shift) & 0xff;
        hash = Math.imul(hash, 0x01000193) >>> 0;
      }
    };

    feedU32(tracks);
    feedU32(spaces);
    feedU32(sortedBars.length);
    for (let i = 0; i < sortedBars.length; i++) {
      feedU32(sortedBars[i]);
    }

    return {
      tracks,
      spaces,
      bars: sortedBars.length,
      bar_hash: "fnv1a:" + hash.toString(16).padStart(8, "0"),
    };
  }

  /**
   * Verifies parsed extended data integrity against the loaded .tbt song structure.
   * Returns { status: "match" | "missing" | "modified", changes: string[], expected, actual }.
   */
  function verifyIntegrity(data, songStructure) {
    if (!data || !data.integrity) {
      return {
        status: "missing",
        changes: [],
        expected: null,
        actual: computeIntegrity(songStructure),
      };
    }

    const expected = data.integrity;
    const actual = computeIntegrity(songStructure);
    const changes = [];

    if (typeof expected.tracks === "number" && expected.tracks !== actual.tracks) {
      changes.push(`Track count changed (${expected.tracks} -> ${actual.tracks})`);
    }
    if (typeof expected.spaces === "number" && expected.spaces !== actual.spaces) {
      changes.push(`Song length changed (${expected.spaces} -> ${actual.spaces} spaces)`);
    }
    if (typeof expected.bars === "number" && expected.bars !== actual.bars) {
      changes.push(`Bar count changed (${expected.bars} -> ${actual.bars})`);
    }
    if (
      typeof expected.bar_hash === "string" &&
      expected.bar_hash !== actual.bar_hash &&
      changes.length === 0
    ) {
      changes.push(`Bar positions changed (${expected.bar_hash} -> ${actual.bar_hash})`);
    }

    return {
      status: changes.length === 0 ? "match" : "modified",
      changes,
      expected,
      actual,
    };
  }

  /**
   * Escapes any non-ASCII characters (U+0080+) to \uXXXX and prevents literal `?>`
   * inside JSON string literals by escaping `>` as `\u003e`.
   */
  function escapeJsonAscii(jsonStr) {
    let out = "";
    for (let i = 0; i < jsonStr.length; i++) {
      const code = jsonStr.charCodeAt(i);
      if (code === 0x3f /* '?' */ && jsonStr.charCodeAt(i + 1) === 0x3e /* '>' */) {
        out += "?\\u003e";
        i += 1;
      } else if (code > 0x7e) {
        out += "\\u" + code.toString(16).padStart(4, "0");
      } else {
        out += jsonStr[i];
      }
    }
    return out;
  }

  function stripEmbeddedBlockAndPadding(rawComment) {
    const normalized = String(rawComment == null ? "" : rawComment).replace(/\r\n|\r/g, "\n");
    const openIdx = normalized.indexOf(OPEN_TAG);
    if (openIdx === -1) {
      return {
        found: false,
        userComment: normalized,
        jsonText: null,
        trailingText: "",
        error: null,
      };
    }

    // Trim trailing padding newlines inserted right before OPEN_TAG
    let prefix = normalized.slice(0, openIdx);
    prefix = prefix.replace(/\n+$/, "");

    const afterOpenLine = normalized.indexOf("\n", openIdx);
    if (afterOpenLine === -1) {
      return {
        found: true,
        userComment: prefix,
        jsonText: null,
        trailingText: "",
        error: "Found opening <?rbt tag without payload or closing ?>",
      };
    }

    const closeIdx = normalized.indexOf(CLOSE_TAG, afterOpenLine + 1);
    if (closeIdx === -1) {
      return {
        found: true,
        userComment: prefix,
        jsonText: null,
        trailingText: "",
        error: "Found opening <?rbt tag without matching closing ?>",
      };
    }

    const jsonText = normalized.slice(afterOpenLine + 1, closeIdx).trim();
    const trailingText = normalized.slice(closeIdx + CLOSE_TAG.length).trim();

    return {
      found: true,
      userComment: prefix,
      jsonText,
      trailingText,
      error: null,
    };
  }

  /**
   * Extracts and validates the `<?rbt ... ?>` block from a raw `.tbt` metadata.comment string.
   * Always non-throwing; returns:
   *   {
   *     status: "none" | "ok" | "invalid",
   *     userComment: string,
   *     data: object | null,
   *     warnings: string[],
   *     error: string | null
   *   }
   */
  function extract(rawComment) {
    const warnings = [];
    const split = stripEmbeddedBlockAndPadding(rawComment);

    if (!split.found) {
      return {
        status: "none",
        userComment: split.userComment,
        data: null,
        warnings,
        error: null,
      };
    }

    if (split.error) {
      return {
        status: "invalid",
        userComment: split.userComment,
        data: null,
        warnings,
        error: split.error,
      };
    }

    if (split.trailingText) {
      warnings.push("Unexpected non-empty text after closing ?> tag was ignored.");
    }

    let rawObj;
    try {
      rawObj = JSON.parse(split.jsonText);
    } catch (err) {
      return {
        status: "invalid",
        userComment: split.userComment,
        data: null,
        warnings,
        error: "Failed to parse <?rbt JSON payload: " + (err && err.message ? err.message : String(err)),
      };
    }

    if (!rawObj || typeof rawObj !== "object" || Array.isArray(rawObj)) {
      return {
        status: "invalid",
        userComment: split.userComment,
        data: null,
        warnings,
        error: "<?rbt payload must be a JSON object.",
      };
    }

    if (typeof rawObj.v === "number" && rawObj.v > SPEC_VERSION) {
      warnings.push(
        `File uses newer extended format v${rawObj.v} (reader supports v${SPEC_VERSION}); unknown fields will be preserved.`
      );
    }

    const data = normalizeData(rawObj, warnings);
    return {
      status: "ok",
      userComment: split.userComment,
      data,
      warnings,
      error: null,
    };
  }

  /**
   * Normalizes a parsed or user-constructed extended data object while preserving unknown
   * keys for forward-compatible round-tripping.
   */
  function normalizeData(input, warnings) {
    const warnList = Array.isArray(warnings) ? warnings : [];
    const out = {};

    // Preserve unknown top-level properties first so known normalized fields override them cleanly
    const knownTopKeys = new Set(["v", "integrity", "meta", "sections", "tracks"]);
    for (const k of Object.keys(input || {})) {
      if (!knownTopKeys.has(k)) {
        out[k] = input[k];
      }
    }

    out.v = typeof input.v === "number" && input.v >= 1 ? Math.floor(input.v) : SPEC_VERSION;

    if (input.integrity && typeof input.integrity === "object") {
      out.integrity = {
        tracks: toNonNegInt(input.integrity.tracks, 0),
        spaces: toNonNegInt(input.integrity.spaces, 0),
        bars: toNonNegInt(input.integrity.bars, 0),
        bar_hash: typeof input.integrity.bar_hash === "string" ? input.integrity.bar_hash : "",
      };
    }

    if (input.meta && typeof input.meta === "object") {
      const m = {};
      const knownMeta = new Set(["year", "genre", "url", "copyright", "bpm_decimal", "notes"]);
      for (const k of Object.keys(input.meta)) {
        if (!knownMeta.has(k)) m[k] = input.meta[k];
      }
      if (input.meta.year != null && input.meta.year !== "") {
        m.year = typeof input.meta.year === "number"
          ? Math.floor(input.meta.year)
          : String(input.meta.year);
      }
      if (typeof input.meta.genre === "string" && input.meta.genre.trim()) {
        m.genre = input.meta.genre;
      }
      if (typeof input.meta.url === "string" && input.meta.url.trim()) {
        m.url = input.meta.url;
      }
      if (typeof input.meta.copyright === "string" && input.meta.copyright.trim()) {
        m.copyright = input.meta.copyright;
      }
      if (typeof input.meta.bpm_decimal === "number" && Number.isFinite(input.meta.bpm_decimal)) {
        m.bpm_decimal = Math.min(500, Math.max(20, input.meta.bpm_decimal));
      }
      if (typeof input.meta.notes === "string" && input.meta.notes.length > 0) {
        m.notes = input.meta.notes;
      }
      if (Object.keys(m).length > 0) {
        out.meta = m;
      }
    }

    if (Array.isArray(input.sections)) {
      const secs = [];
      for (const sec of input.sections) {
        if (!sec || typeof sec !== "object") continue;
        if (typeof sec.name !== "string" || sec.name.trim() === "") continue;
        const entry = {
          space: toNonNegInt(sec.space, 0),
          name: sec.name,
        };
        const hex = normalizeHexColor(sec.color);
        if (hex) entry.color = hex;
        else if (sec.color != null) warnList.push(`Ignored invalid section color: ${sec.color}`);
        secs.push(entry);
      }
      secs.sort((a, b) => a.space - b.space);
      if (secs.length > 0) {
        out.sections = secs;
      }
    }

    if (input.tracks && typeof input.tracks === "object" && !Array.isArray(input.tracks)) {
      const tracksOut = {};
      const sortedKeys = Object.keys(input.tracks).sort((a, b) => Number(a) - Number(b));
      for (const key of sortedKeys) {
        if (!/^\d+$/.test(key)) continue;
        const src = input.tracks[key];
        if (!src || typeof src !== "object") continue;

        const tr = {};
        const knownTr = new Set([
          "title",
          "subtitle",
          "color",
          "capo",
          "initial_cc7",
          "initial_cc11",
          "ui",
          "cc7",
          "cc11",
          "titles",
          "colors",
        ]);
        for (const k of Object.keys(src)) {
          if (!knownTr.has(k)) tr[k] = src[k];
        }

        if (typeof src.title === "string" && src.title.length > 0) tr.title = src.title;
        if (typeof src.subtitle === "string" && src.subtitle.length > 0) tr.subtitle = src.subtitle;

        const hex = normalizeHexColor(src.color);
        if (hex) tr.color = hex;
        else if (src.color != null) warnList.push(`Ignored invalid track ${key} color: ${src.color}`);

        if (typeof src.capo === "number" && Number.isFinite(src.capo)) {
          const capo = clampInt(src.capo, 0, 24);
          if (capo > 0) tr.capo = capo;
        }
        if (typeof src.initial_cc7 === "number" && Number.isFinite(src.initial_cc7)) {
          tr.initial_cc7 = clampInt(src.initial_cc7, 0, 127);
        }
        if (typeof src.initial_cc11 === "number" && Number.isFinite(src.initial_cc11)) {
          tr.initial_cc11 = clampInt(src.initial_cc11, 0, 127);
        }

        if (src.ui && typeof src.ui === "object") {
          const ui = {};
          if (typeof src.ui.collapsed === "boolean") ui.collapsed = src.ui.collapsed;
          if (typeof src.ui.hide_text === "boolean") ui.hide_text = src.ui.hide_text;
          if (Object.keys(ui).length > 0) tr.ui = ui;
        }

        const cc7 = normalizeBytePairs(src.cc7);
        if (cc7.length > 0) tr.cc7 = cc7;

        const cc11 = normalizeBytePairs(src.cc11);
        if (cc11.length > 0) tr.cc11 = cc11;

        const titles = normalizeStringPairs(src.titles, false);
        if (titles.length > 0) tr.titles = titles;

        const colors = normalizeStringPairs(src.colors, true, warnList);
        if (colors.length > 0) tr.colors = colors;

        if (Object.keys(tr).length > 0) {
          tracksOut[key] = tr;
        }
      }
      if (Object.keys(tracksOut).length > 0) {
        out.tracks = tracksOut;
      }
    }

    return out;
  }

  /**
   * Serializes extended data into the ASCII-safe `<?rbt ... ?>` block string (using CRLF).
   * Options: { compact?: boolean, songStructure?: { trackCount, spaceCount, barSpaces } }
   */
  function encodeBlock(data, options) {
    const opts = options || {};
    const cloned = Object.assign({}, data || {});
    if (opts.songStructure) {
      cloned.integrity = computeIntegrity(opts.songStructure);
    }
    const normalized = normalizeData(cloned);
    const jsonRaw = opts.compact
      ? JSON.stringify(normalized)
      : JSON.stringify(normalized, null, 2);
    const jsonAscii = escapeJsonAscii(jsonRaw).replace(/\r\n|\r|\n/g, "\r\n");
    return OPEN_TAG + "\r\n" + jsonAscii + "\r\n" + CLOSE_TAG;
  }

  /**
   * Combines editable user comments and extended data into a ready-to-save `.tbt` comment string.
   * Automatically compacts JSON and reduces blank-line padding if pretty output exceeds 65,535 bytes.
   * Throws an Error if even compact output exceeds `.tbt`'s 65,535-byte Pascal2 limit.
   *
   * Options:
   *   - paddingLines?: number (default 28)
   *   - compact?: boolean (default false, auto-enables if needed to fit 65,535 bytes)
   *   - songStructure?: { trackCount, spaceCount, barSpaces }
   */
  function embed(userComment, data, options) {
    const opts = options || {};
    // Strip any accidental <?rbt block if caller passed raw comment directly
    const cleanUser = stripEmbeddedBlockAndPadding(userComment)
      .userComment
      .replace(/\r\n|\r|\n/g, "\r\n");

    const hasExtData =
      data &&
      typeof data === "object" &&
      (Boolean(opts.songStructure) ||
        Boolean(data.meta && Object.keys(data.meta).length) ||
        Boolean(data.sections && data.sections.length) ||
        Boolean(data.tracks && Object.keys(data.tracks).length));

    if (!hasExtData) {
      if (cleanUser.length > MAX_COMMENT_BYTES) {
        throw new Error(
          `User comment length (${cleanUser.length} bytes) exceeds .tbt 65535-byte limit.`
        );
      }
      return cleanUser;
    }

    const padCount =
      typeof opts.paddingLines === "number" && opts.paddingLines >= 0
        ? Math.floor(opts.paddingLines)
        : DEFAULT_PADDING_LINES;

    const buildFull = (padLines, compact) => {
      const block = encodeBlock(data, {
        compact,
        songStructure: opts.songStructure,
      });
      if (cleanUser.length === 0) {
        return "\r\n".repeat(padLines) + block;
      }
      return cleanUser + "\r\n".repeat(padLines + 1) + block;
    };

    let candidate = buildFull(padCount, Boolean(opts.compact));
    if (byteLengthLatin1(candidate) <= MAX_COMMENT_BYTES) {
      return candidate;
    }

    // Fallback 1: compact JSON with normal padding
    candidate = buildFull(padCount, true);
    if (byteLengthLatin1(candidate) <= MAX_COMMENT_BYTES) {
      return candidate;
    }

    // Fallback 2: compact JSON with minimal 1-line separator
    candidate = buildFull(1, true);
    if (byteLengthLatin1(candidate) <= MAX_COMMENT_BYTES) {
      return candidate;
    }

    throw new Error(
      `Combined comment + <?rbt payload (${byteLengthLatin1(candidate)} bytes) exceeds .tbt maximum of ${MAX_COMMENT_BYTES} bytes.`
    );
  }

  /**
   * Resolves the effective extended state for a given track at a given plain-space index.
   * Useful during playback or rendering track headers/mixers.
   */
  function resolveTrackStateAtSpace(data, trackIndex, space, fallbackTitle) {
    const tr =
      data && data.tracks && data.tracks[String(trackIndex)]
        ? data.tracks[String(trackIndex)]
        : null;

    let title = fallbackTitle || "";
    if (tr && tr.title) title = tr.title;
    if (tr && Array.isArray(tr.titles)) {
      for (let i = 0; i < tr.titles.length; i++) {
        if (tr.titles[i][0] <= space) {
          title = tr.titles[i][1] || (tr.title || fallbackTitle || "");
        } else {
          break;
        }
      }
    }

    let color = tr && tr.color ? tr.color : null;
    if (tr && Array.isArray(tr.colors)) {
      for (let i = 0; i < tr.colors.length; i++) {
        if (tr.colors[i][0] <= space) {
          color = tr.colors[i][1] || color;
        } else {
          break;
        }
      }
    }

    let cc7 = tr && typeof tr.initial_cc7 === "number" ? tr.initial_cc7 : null;
    if (tr && Array.isArray(tr.cc7)) {
      for (let i = 0; i < tr.cc7.length; i++) {
        if (tr.cc7[i][0] <= space) cc7 = tr.cc7[i][1];
        else break;
      }
    }

    let cc11 = tr && typeof tr.initial_cc11 === "number" ? tr.initial_cc11 : null;
    if (tr && Array.isArray(tr.cc11)) {
      for (let i = 0; i < tr.cc11.length; i++) {
        if (tr.cc11[i][0] <= space) cc11 = tr.cc11[i][1];
        else break;
      }
    }

    return {
      title,
      subtitle: tr && tr.subtitle ? tr.subtitle : "",
      color,
      capo: tr && typeof tr.capo === "number" ? tr.capo : 0,
      cc7,
      cc11,
      ui: tr && tr.ui ? Object.assign({}, tr.ui) : {},
    };
  }

  /**
   * Returns the active section at or immediately before `space`, or null.
   */
  function resolveSectionAtSpace(data, space) {
    if (!data || !Array.isArray(data.sections) || data.sections.length === 0) {
      return null;
    }
    let active = null;
    for (let i = 0; i < data.sections.length; i++) {
      if (data.sections[i].space <= space) active = data.sections[i];
      else break;
    }
    return active;
  }

  // --- Internal helpers ---

  function toNonNegInt(val, fallback) {
    return typeof val === "number" && Number.isFinite(val)
      ? Math.max(0, Math.floor(val))
      : fallback;
  }

  function clampInt(val, min, max) {
    return Math.min(max, Math.max(min, Math.round(val)));
  }

  function normalizeHexColor(c) {
    if (typeof c !== "string") return null;
    const trimmed = c.trim();
    if (!HEX_COLOR_RE.test(trimmed)) return null;
    return trimmed.toUpperCase();
  }

  function normalizeBytePairs(arr) {
    if (!Array.isArray(arr)) return [];
    const bySpace = new Map();
    for (const pair of arr) {
      if (!Array.isArray(pair) || pair.length < 2) continue;
      if (typeof pair[0] !== "number" || typeof pair[1] !== "number") continue;
      bySpace.set(toNonNegInt(pair[0], 0), clampInt(pair[1], 0, 127));
    }
    return Array.from(bySpace.entries()).sort((a, b) => a[0] - b[0]);
  }

  function normalizeStringPairs(arr, validateHex, warnList) {
    if (!Array.isArray(arr)) return [];
    const bySpace = new Map();
    for (const pair of arr) {
      if (!Array.isArray(pair) || pair.length < 2) continue;
      if (typeof pair[0] !== "number" || typeof pair[1] !== "string") continue;
      const sp = toNonNegInt(pair[0], 0);
      if (validateHex) {
        const hex = normalizeHexColor(pair[1]);
        if (hex) bySpace.set(sp, hex);
        else if (warnList) warnList.push(`Ignored invalid color event at space ${sp}: ${pair[1]}`);
      } else {
        bySpace.set(sp, pair[1]);
      }
    }
    return Array.from(bySpace.entries()).sort((a, b) => a[0] - b[0]);
  }

  function byteLengthLatin1(str) {
    // `.tbt` encodes each Unicode char as 1 byte (chars > 255 map to '?').
    return str.length;
  }

export {
  OPEN_TAG,
  CLOSE_TAG,
  DEFAULT_PADDING_LINES,
  MAX_COMMENT_BYTES,
  computeIntegrity,
  verifyIntegrity,
  escapeJsonAscii,
  extract,
  encodeBlock,
  embed,
  resolveTrackStateAtSpace,
  resolveSectionAtSpace,
};

const RbtExt = {
  SPEC_VERSION,
  OPEN_TAG,
  CLOSE_TAG,
  DEFAULT_PADDING_LINES,
  MAX_COMMENT_BYTES,
  computeIntegrity,
  verifyIntegrity,
  escapeJsonAscii,
  extract,
  encodeBlock,
  embed,
  resolveTrackStateAtSpace,
  resolveSectionAtSpace,
};

export default RbtExt;

