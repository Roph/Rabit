//! `mock-rsynth-pipe` — a standalone test harness for the Rabit ↔ rSynth
//! "Direct Link" named pipe.
//!
//! It stands in for rSynth's server side: it creates the `\\.\pipe\rsynth-midi`
//! named pipe (on Windows), accepts Rabit's connection, decodes the framed
//! MIDI packets, and prints every message it receives. Use it to verify that
//! Rabit's pipe output is correct *before* rSynth implements the server, or
//! to debug the handshake in isolation.
//!
//! Build & run (Windows):
//!
//! ```text
//! cargo run --bin mock-rsynth-pipe
//! ```
//!
//! Then in Rabit, pick "rSynth (Direct Link)" as the MIDI output and play.
//!
//! On non-Windows dev hosts it falls back to a Unix domain socket so the
//! framing can be exercised anywhere; pass `--socket <path>` to override.
//! This is a development aid — rSynth itself only needs the Windows
//! named-pipe server in `pipe_link::server`.
//!
//! NOTE: only one process can own the production pipe name at a time. If a
//! real rSynth is already listening, stop it first, or pass `--pipe <name>`
//! to use a scratch pipe name.

// The protocol module is a plain file shared with the main binary; pull it in
// by path so this harness and Rabit always speak the identical framing. The
// harness only *decodes*, so client-side items are intentionally unused here.
#[allow(dead_code)]
#[path = "../pipe_link.rs"]
mod pipe_link;

use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

#[cfg(unix)]
use std::sync::Mutex;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Optional overrides: --pipe <name> (Windows), --socket <path> (unix),
    // --quiet (suppress per-message logging).
    let mut pipe_name = pipe_link::PIPE_NAME.to_string();
    let mut socket_path: Option<String> = None;
    let mut quiet = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--pipe" => {
                if i + 1 < args.len() {
                    pipe_name = args[i + 1].clone();
                    i += 1;
                }
            }
            "--socket" => {
                if i + 1 < args.len() {
                    socket_path = Some(args[i + 1].clone());
                    i += 1;
                }
            }
            "--quiet" => quiet = true,
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }

    let count = Arc::new(AtomicU64::new(0));
    let start = Instant::now();
    let c = Arc::clone(&count);
    let on_message = move |msg: &[u8]| {
        let n = c.fetch_add(1, Ordering::Relaxed) + 1;
        if !quiet {
            let elapsed = start.elapsed().as_secs_f64();
            let tag = if pipe_link::is_all_notes_off(msg) {
                "  [stop-everything]"
            } else {
                ""
            };
            println!("[{elapsed:6.2}s] #{:<5} {}{tag}", n, pipe_link::describe(msg));
            let _ = std::io::stdout().flush();
        }
    };

    eprintln!("mock-rsynth-pipe: waiting for a Rabit connection (Ctrl-C to quit)");

    #[cfg(windows)]
    {
        let _ = &socket_path; // parsed for CLI parity; unused on Windows
        eprintln!(
            "listening on {} — select \"rSynth (Direct Link)\" in Rabit's MIDI output",
            pipe_link::PIPE_PATH
        );
        if let Err(e) = pipe_link::server::run(&pipe_name, on_message) {
            eprintln!("server error: {e}");
            eprintln!("(is another rSynth/mock instance already owning this pipe?)");
            std::process::exit(1);
        }
    }
    #[cfg(unix)]
    {
        let _ = &pipe_name; // parsed for CLI parity; unused on unix
        let path = std::path::PathBuf::from(
            socket_path.unwrap_or_else(|| "/tmp/rsynth-midi.sock".to_string()),
        );
        eprintln!("(non-Windows host) listening on Unix socket {}", path.display());
        // The unix server wants Fn + Send + 'static; wrap the handler in a
        // Mutex so the shared counter/closure can be captured by reference.
        let handler = Arc::new(Mutex::new(on_message));
        if let Err(e) = pipe_link::server::run(&path, move |msg| {
            if let Ok(f) = handler.lock() {
                f(msg);
            }
        }) {
            eprintln!("server error: {e}");
            std::process::exit(1);
        }
    }
}