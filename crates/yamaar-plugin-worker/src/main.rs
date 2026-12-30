//! yamaar-plugin-worker - loads plug-in modules for the application (CP09c). Speaks the framed protocol of
//! `yamaar-plugin-sandbox` on stdin/stdout. Crash isolation, NOT a security sandbox.
//!
//! * fd-guard: the protocol uses a private copy of stdout; fd 1 is redirected to stderr.
//! * A reader thread reads requests. End of input or a bad frame means the application is gone or distrusts us: the worker
//!   ends its process group and itself, at once - even while the main thread is stuck inside a plug-in.
//! * The same program on Linux, Windows and macOS; `sys` holds what differs. What was checked where is said in
//!   `docs/architecture/PLUGIN-HOST.md`.
mod audio;
mod control;
mod serve;
#[cfg_attr(windows, path = "sys_windows.rs")]
mod sys;

use std::io::{BufReader, Write};
use std::sync::mpsc::channel;
use yamaar_plugin_sandbox::protocol::{read_frame, write_frame, Message, VERSION};

fn main() {
    // CP09f: `yamaar-plugin-worker audio <shared-memory file> <bundle> <class id hex> <sample rate>`
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("audio") {
        // whatever the plug-in started ends with the worker, also when it could not be used
        sys::kill_group_and_exit(audio::run(&args[2..]));
    }
    let mut out = match sys::guard_stdout() {
        Ok(f) => f,
        Err(e) => {
            eprintln!("yamaar-plugin-worker: {e}");
            std::process::exit(3);
        }
    };
    sys::prepare_main_thread();
    let (tx, rx) = channel::<Message>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut input = BufReader::new(stdin.lock());
        loop {
            match read_frame(&mut input) {
                Ok(Some(m)) => {
                    if tx.send(m).is_err() {
                        break;
                    }
                }
                Ok(None) => sys::kill_group_and_exit(0),
                Err(e) => {
                    eprintln!("yamaar-plugin-worker: bad input, leaving: {e:?}");
                    sys::kill_group_and_exit(4)
                }
            }
        }
    });
    if write_frame(
        &mut out,
        &Message::Hello {
            protocol: VERSION,
            pid: std::process::id(),
            build: yamaar_plugin_sandbox::build_id::WORKER_BUILD_ID,
        },
    )
    .is_err()
    {
        sys::kill_group_and_exit(5);
    }
    while let Ok(m) = rx.recv() {
        match serve::handle(m) {
            Some(reply) => {
                if write_frame(&mut out, &reply).is_err() || out.flush().is_err() {
                    sys::kill_group_and_exit(5);
                }
            }
            None => break, // Shutdown
        }
    }
    // a polite goodbye: leave by our own code (0), do not signal the group (that would include ourselves)
    sys::exit_now(0);
}
