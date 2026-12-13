# rSynth Direct Link — Named-Pipe MIDI Protocol

**Status:** Rabit side implemented (v0.5). rSynth server side *not yet implemented* — this
document is the contract for it. A reference server and a test harness ship in this repo
(see [Reference implementation](#reference-implementation)).

Rabit ("Direct Link") streams MIDI to a running rSynth over a **Windows named pipe**, with
no virtual MIDI cable and no audio-driver dependency. rSynth creates the pipe; Rabit
connects and writes.

```
┌────────┐   \\.\pipe\rsynth-midi    ┌────────┐
│ Rabit  │ ───[len][midi]...───────▶ │ rSynth │ ──▶ dispatch_midi_message()
│ client │      (named pipe)         │ server │
└────────┘                           └────────┘
```

---

## 1. Transport

| Property            | Value                                                        |
|---------------------|--------------------------------------------------------------|
| Pipe name           | `\\.\pipe\rsynth-midi`                                        |
| Pipe mode           | **Message mode** (`PIPE_TYPE_MESSAGE`), blocking               |
| Access              | `PIPE_ACCESS_INBOUND` (client writes, server reads)            |
| Server (creator)    | **rSynth** — calls `CreateNamedPipeW`, then `ConnectNamedPipe` |
| Client (opener)     | **Rabit** — `CreateFileW` with `GENERIC_WRITE` (write-only)    |
| Instances           | Recreate a fresh instance after each client disconnects, so a restarted Rabit can reconnect |
| Security            | Default (current-user/session). Harden the DACL if you need to restrict it. |

Rabit opens the pipe **write-only**. If rSynth ever wants a return channel (e.g. a
"ready" ack), the pipe must be `PIPE_ACCESS_DUPLEX` *and* Rabit must open it
read+write — a client change. Today the link is one-way (Rabit → rSynth).

Rabit probes for the pipe before offering it as a device, using `WaitNamedPipeW` with a
1 ms timeout. It treats `ERROR_PIPE_BUSY` (231) and `ERROR_SEM_TIMEOUT` (121) as "pipe
exists" (busy == an instance is there but occupied). So rSynth should create at least one
pipe instance and keep it available.

## 2. Framing

Each MIDI message is one **packet**:

```
┌─────────┬────────────────────────────┐
│ len: u8 │ payload: len bytes (1..=63)│
└─────────┴────────────────────────────┘
```

- `len` is the payload length, **1..=63**. A packet is therefore **2..=64 bytes** on the
  wire. `len == 0` and `len > 63` are protocol violations (Rabit never sends them).
- `payload` is the **raw MIDI message bytes** — typically 3 (`status, data1, data2`), or 2
  for channel messages like Program Change (`status, data1`).
- **No running status.** Every message is sent in full.
- One `WriteFile` per packet from Rabit. In message mode each write is one message, but a
  robust server must still **re-frame** (a packet can straddle read boundaries if the pipe
  is ever opened in byte mode or the read buffer is small). Use `PipeDecoder` (§4).

## 3. Message set Rabit sends

All messages are standard MIDI channel messages. `n` = channel (0..15) in the low nibble
of the status byte.

| Purpose              | Status   | Bytes (payload)                          |
|----------------------|----------|------------------------------------------|
| Note On              | `0x9n`   | `note, velocity`                          |
| Note Off             | `0x8n`   | `note, 0`                                 |
| Program Change       | `0xCn`   | `program`  *(2-byte payload)*             |
| Control Change       | `0xBn`   | `controller, value`                       |
| Pitch Bend           | `0xEn`   | `lsb, msb`  (14-bit, centered at 8192)    |
| **Stop everything**  | `0xBn`   | `123, 0` (All Notes Off) **and** `120, 0` (All Sound Off) |

Controllers Rabit uses: `0` (Bank Select), `1` (Mod Wheel), `7` (Volume, set to 127),
`10` (Pan), `91` (Reverb), `93` (Chorus).

On **stop**, Rabit emits the stop-everything pair (CC 123 then CC 120, value 0) for **all
16 channels** — 32 messages. Treat either CC 123 or CC 120 with value 0 as "stop".

## 4. Reference implementation

This repo contains a dependency-free protocol module and a runnable harness:

- **`src/pipe_link.rs`** — the protocol, in one std-only file:
  - `encode_packet(msg) -> Option<Vec<u8>>` — client framing (what Rabit writes).
  - `PipeDecoder` — incremental server-side re-framing; `feed(&[u8]) -> Vec<Vec<u8>>`
    returns every MIDI message completed by a chunk of bytes, buffering partial packets
    and resyncing on violations.
  - `server::run(pipe_name, on_message)` — **Windows named-pipe server** (the piece rSynth
    needs to grow): creates instances, waits for a client, reads packets, decodes, and
    calls `on_message(&[u8])` per MIDI message. Recreates the instance on disconnect.
  - `describe(msg)` / `is_all_notes_off(msg)` — logging helpers.
  - Unit + end-to-end tests (`#[cfg(test)]`), including a test that splits a packet across
    two writes and confirms the decoder re-frames it.
- **`src/bin/mock-rsynth-pipe.rs`** — a standalone server you can run to watch Rabit's
  output live: `cargo run --bin mock-rsynth-pipe`. It prints every decoded message.
  (On non-Windows hosts it falls back to a Unix domain socket so the framing can be
  exercised anywhere; that is a dev aid only.)

`pipe_link.rs` is included by the main binary (`mod pipe_link;` in `main.rs`) and by the
mock harness (`#[path = "../pipe_link.rs"] mod pipe_link;`), so Rabit's wire format and the
test harness can never drift apart. `midi.rs` uses `pipe_link::encode_packet` for its
write path and `pipe_link::PIPE_PATH` for the pipe path.

## 5. What rSynth needs to do

rSynth already funnels live MIDI into
`midi_engine.rs::AudioThreadDsp::dispatch_midi_message(&mut self, shared_audio, status,
data1, data2, from_file_sequencer)`. The Direct Link server should decode each packet and
call that with `from_file_sequencer = false` (it is a live input, like the midir port):

```text
on each decoded MIDI message (status, data1, data2):
    dispatch_midi_message(shared_audio, status, data1, data2, false)
```

Concretely, in rSynth:

1. Add a dependency-free copy of (or link to) `pipe_link.rs`.
2. Spawn `pipe_link::server::run("rsynth-midi", |msg| { ... })` on a background thread at
   startup. The closure needs `&mut` access to the DSP/dispatch path — mirror how the
   existing midir `MidiInput` callback delivers into `dispatch_midi_message` (likely via the
   same channel/queue the hardware input uses).
3. Re-frame with `PipeDecoder` (the server already does this for you).
4. Dispatch each 2–3 byte message as above. Handle messages shorter than 3 bytes (Program
   Change) by passing `data2 = 0`.
5. Keep the server running for the app's lifetime; recreate pipe instances on client
   disconnect (the reference `server::run` loop already does this).

## 6. Testing the link

**Protocol tests (any OS, no GUI deps):**

```bash
rustc --test src/pipe_link.rs -o pipe_link_test && ./pipe_link_test
```

10 tests: framing, re-framing across split/coalesced reads, violation resync, a 200-message
random-split stream, and an end-to-end round-trip (mock server + client) over a real
transport (Unix socket on Linux/macOS).

**Live harness (Windows):**

```powershell
# Terminal 1 — pretend to be rSynth, log everything Rabit sends:
cargo run --bin mock-rsynth-pipe

# Terminal 2 — Rabit, with "rSynth (Direct Link)" selected as MIDI output:
cargo run
```

**End-to-end on Windows:** `cargo test` also runs `e2e_named_pipe_roundtrip`, which starts
the real named-pipe server on a scratch pipe name (`rsynth-midi-selftest-<pid>`, so it can't
collide with a production rSynth) and asserts the decoded stream matches what was sent.

## 7. Notes & limits

- **One-way.** No ack/readback; Rabit opens write-only. A return channel needs a client
  change (§1).
- **Notes only.** The pipe carries performance MIDI. Tempo/song structure is not streamed —
  Rabit's SMF/TXT export (`tbt.rs`) covers full-song interchange separately.
- **Single consumer.** The production pipe name is owned by one rSynth at a time. Use
  `--pipe <name>` on the mock harness (or a distinct `PIPE_NAME`) to run side-by-side tests.
- **Constants are verified** against the Windows SDK / mingw-w64 headers
  (`PIPE_ACCESS_INBOUND=0x1`, `PIPE_TYPE_MESSAGE=0x4`, `ERROR_BROKEN_PIPE=109`,
  `ERROR_PIPE_CONNECTED=535`, `ERROR_PIPE_LISTENING=536`, `ERROR_PIPE_BUSY=231`,
  `ERROR_SEM_TIMEOUT=121`).
- **`midi.rs::probe_rsynth_pipe`** currently hard-codes the wide-string pipe path. It
  matches `pipe_link::PIPE_PATH`; consider deriving it from the constant so the path has a
  single source of truth (optional cleanup).