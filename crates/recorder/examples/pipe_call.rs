//! Send one request to a running recorder and print the reply, for trying the control pipe by
//! hand. The recorder is found through `ENDROLL_HOME` like everywhere else. The request is
//! the first argument or, without one, the first line of standard input (PowerShell strips
//! the quotes from arguments, so pipe it there).
//!
//!     cargo run -q -p end-recorder --example pipe_call -- '{"cmd":"status"}'
//!     '{"cmd":"countdown","action":"command","id":1,"command":"start"}' | pipe_call

use end_core::ipc::{self, Request};

fn main() {
    let line = std::env::args().nth(1).unwrap_or_else(|| {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        line
    });
    let request: Request = match serde_json::from_str(line.trim().trim_start_matches('\u{feff}')) {
        Ok(request) => request,
        Err(e) => {
            eprintln!("usage: pipe_call '<one request as JSON>' (or on standard input); {e}");
            std::process::exit(2);
        }
    };
    match ipc::send(request) {
        Ok(response) => println!("{}", serde_json::to_string(&response).unwrap_or_default()),
        Err(e) => {
            eprintln!("no answer: {e}");
            std::process::exit(1);
        }
    }
}
