# rSynth Direct Link — Named Pipe MIDI Specification (Rabit v0.5+)

Rabit can stream real-time MIDI events directly into **rSynth** on Windows without requiring a third-party virtual MIDI cable driver (such as loopMIDI). This document contains the complete protocol specification and ready-to-implement Rust/Win32 server pattern for the rSynth workspace.

---

## 1. Transport & Endpoint Details

| Property | Value |
| :--- | :--- |
| **Platform** | Windows (`#[cfg(target_os = "windows")]`) |
| **Pipe Name** | `\\.\pipe\rsynth-midi` |
| **Direction** | Unidirectional: Rabit writes MIDI → rSynth reads MIDI (`PIPE_ACCESS_INBOUND` on server, `OpenOptions::write(true)` on client) |
| **Pipe Mode** | Byte stream (`PIPE_TYPE_BYTE \| PIPE_READMODE_BYTE \| PIPE_WAIT`) |
| **Display Name in Rabit** | `"rSynth (Direct Link)"` |

---

## 2. Wire Framing Protocol

Every MIDI message is sent as a single length-prefixed packet inside one `write_all` call:

```text
┌──────────────┬───────────────────────────────────────┐
│ Byte 0: len  │ Bytes 1..=len: raw MIDI message bytes │
│ (u8: 1..=63) │ e.g. [0x90, 0x3C, 0x64]               │
└──────────────┴───────────────────────────────────────┘
```

- **Byte 0 (`len`)**: Unsigned 8-bit payload length (`1..=63`). Standard MIDI channel messages are 2 or 3 bytes (`Program Change = 2`, `Note On / Note Off / CC / Pitch Bend = 3`).
- **Bytes `1..=len`**: Standard MIDI 1.0 status + data bytes.
- Because `\\.\pipe\rsynth-midi` is a reliable ordered IPC stream and packets are small (3–4 bytes total), reading `[len; 1]` followed by `read_exact(&mut buf[..len as usize])` yields exact zero-allocation message boundaries.

---

## 3. MIDI Messages Emitted by Rabit

rSynth should process the incoming packets exactly like normal `midir` MIDI input bytes:

- **Note On**: `[0x90 | ch, note, velocity]` (velocity `1..=127`)
- **Note Off**: `[0x80 | ch, note, 0]`
- **Program Change**: `[0xC0 | ch, program]` (`0..=127`)
- **Bank Select (optional)**: `[0xB0 | ch, 0x00, bank]`
- **Control Change**:
  - `CC 7` (Channel Volume), `CC 10` (Pan), `CC 1` (Modulation), `CC 91` (Reverb), `CC 93` (Chorus)
  - `RPN 0` Pitch Bend Range setup (`CC 101=0, CC 100=0, CC 6=24, CC 38=0`)
  - `CC 123` (All Notes Off) & `CC 120` (All Sound Off) across `ch = 0..16` on playback stop
- **Pitch Bend**: `[0xE0 | ch, lsb, msb]` (14-bit centered at `8192`, ±2400 cents range)
- **Metronome Clicks**: Percussion Channel 10 (`0x99`, GM drum key, velocity)

---

## 4. How Rabit Probes for rSynth

Rabit uses a **non-destructive** Win32 `WaitNamedPipeW("\\\\.\\pipe\\rsynth-midi\0", 1)` probe in **Options → MIDI & Metronome** so checking whether rSynth is open **never consumes or disconnects** a listening pipe handle:

- Returns `true` if `WaitNamedPipeW` succeeds OR `GetLastError()` is `ERROR_PIPE_BUSY` (`231`) or `ERROR_SEM_TIMEOUT` (`121`) — i.e. rSynth's named pipe server exists.
- Returns `false` if `GetLastError() == ERROR_FILE_NOT_FOUND` (`2`) — rSynth is not listening yet.

When `"rSynth (Direct Link)"` is selected (or connected on playback/preview), Rabit keeps an already-open write handle alive across stop/start/preview transitions so it does not repeatedly tear down and reconnect the named pipe. If a fresh open hits `ERROR_PIPE_BUSY` (`231`) while rSynth is recycling instances, Rabit calls `WaitNamedPipeW(150)` and retries briefly before reporting failure. If a write returns `BrokenPipe` (for example, if rSynth restarts), Rabit drops the handle cleanly and reconnects automatically on the next note/playback start.

---

## 5. Implementation Guide for rSynth

When working in the **rSynth** workspace:

1. **Zero Extra Crates Needed**: rSynth can implement the pipe server using minimal Win32 FFI (`kernel32` functions `CreateNamedPipeW`, `ConnectNamedPipe`, `DisconnectNamedPipe`, `ReadFile`, `CloseHandle`, `GetLastError`) or `windows-sys`.
2. **Thread Architecture**:
   - Spawn a background `"rsynth-midi-pipe"` thread at startup (or when Direct Link input is enabled).
   - Loop continuously:
     1. Create `\\.\pipe\rsynth-midi` with `CreateNamedPipeW`:
        - `dwOpenMode = PIPE_ACCESS_INBOUND` (`0x0000_0001`)
        - `dwPipeMode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT` (`0x0000_0000`)
        - `nMaxInstances = 255` (`PIPE_UNLIMITED_INSTANCES`)
        - `nOutBufferSize = 0`, `nInBufferSize = 4096`, `nDefaultTimeOut = 50`, `lpSecurityAttributes = null`
     2. Call `ConnectNamedPipe(handle, null_mut())`. Note: if `ConnectNamedPipe` returns `0` AND `GetLastError() == ERROR_PIPE_CONNECTED` (`535`), a client connected between `Create` and `Connect`, so proceed as connected!
     3. While reading packets:
        - Read 1 byte (`len`) via `ReadFile`.
        - If `len == 0` or `ReadFile` returns `0` / `bytes_read == 0` (`ERROR_BROKEN_PIPE = 109`), break out to disconnect.
        - Loop `ReadFile` until `len` payload bytes are read into `msg[..len]`.
        - Forward `&msg[..len]` into the **exact same MIDI handler callback / synth channel queue** used by `midir` MIDI input!
     4. Call `DisconnectNamedPipe(handle)` and `CloseHandle(handle)` (or immediately loop around to create/connect the next listening instance so Rabit can reconnect smoothly after stopping/reconfiguring).
3. **Optional Tip for Seamless Playback Reconnects**:
   - Calling `CreateNamedPipeW` right before closing or keeping a listening pipe ready guarantees zero gap when Rabit closes & reopens ports between `Stop` and `Start`.
   - Forwarding `&msg[..len]` directly into rSynth's existing `midir::MidiInput` message parser keeps velocity curves, GM patch selection, CC modulation, pitch bend, sustain/reverb, and channel routing identical between virtual MIDI cables and Direct Link.

### Reference Server Snippet (for `rSynth`)

```rust
#[cfg(target_os = "windows")]
pub fn start_direct_link_server<F>(on_midi_message: F)
where
    F: Fn(&[u8]) + Send + 'static,
{
    use std::ptr::null_mut;

    const PIPE_ACCESS_INBOUND: u32 = 0x0000_0001;
    const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
    const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
    const PIPE_WAIT: u32 = 0x0000_0000;
    const PIPE_UNLIMITED_INSTANCES: u32 = 255;
    const INVALID_HANDLE_VALUE: isize = -1;
    const ERROR_PIPE_CONNECTED: u32 = 535;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateNamedPipeW(
            lp_name: *const u16,
            dw_open_mode: u32,
            dw_pipe_mode: u32,
            n_max_instances: u32,
            n_out_buffer_size: u32,
            n_in_buffer_size: u32,
            n_default_time_out: u32,
            lp_security_attributes: *mut core::ffi::c_void,
        ) -> isize;
        fn ConnectNamedPipe(h_named_pipe: isize, lp_overlapped: *mut core::ffi::c_void) -> i32;
        fn DisconnectNamedPipe(h_named_pipe: isize) -> i32;
        fn ReadFile(
            h_file: isize,
            lp_buffer: *mut u8,
            n_number_of_bytes_to_read: u32,
            lp_number_of_bytes_read: *mut u32,
            lp_overlapped: *mut core::ffi::c_void,
        ) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
        fn GetLastError() -> u32;
    }

    std::thread::Builder::new()
        .name("rsynth-midi-pipe".to_string())
        .spawn(move || {
            let pipe_name: Vec<u16> = "\\\\.\\pipe\\rsynth-midi\0".encode_utf16().collect();
            loop {
                let handle = unsafe {
                    CreateNamedPipeW(
                        pipe_name.as_ptr(),
                        PIPE_ACCESS_INBOUND,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                        PIPE_UNLIMITED_INSTANCES,
                        0,
                        4096,
                        50,
                        null_mut(),
                    )
                };
                if handle == INVALID_HANDLE_VALUE {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    continue;
                }

                let connected = unsafe { ConnectNamedPipe(handle, null_mut()) } != 0
                    || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;

                if connected {
                    let mut len_buf = [0u8; 1];
                    let mut msg_buf = [0u8; 64];
                    loop {
                        let mut read = 0u32;
                        let ok = unsafe { ReadFile(handle, len_buf.as_mut_ptr(), 1, &mut read, null_mut()) };
                        if ok == 0 || read == 0 {
                            break;
                        }
                        let pkt_len = len_buf[0] as usize;
                        if pkt_len == 0 || pkt_len > msg_buf.len() {
                            break;
                        }
                        let mut total = 0usize;
                        let mut failed = false;
                        while total < pkt_len {
                            let mut n = 0u32;
                            let ok_body = unsafe {
                                ReadFile(
                                    handle,
                                    msg_buf[total..].as_mut_ptr(),
                                    (pkt_len - total) as u32,
                                    &mut n,
                                    null_mut(),
                                )
                            };
                            if ok_body == 0 || n == 0 {
                                failed = true;
                                break;
                            }
                            total += n as usize;
                        }
                        if failed {
                            break;
                        }
                        on_midi_message(&msg_buf[..pkt_len]);
                    }
                    unsafe {
                        DisconnectNamedPipe(handle);
                    }
                }
                unsafe {
                    CloseHandle(handle);
                }
            }
        })
        .ok();
}
```
