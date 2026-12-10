//! `chronicle-cli`: the time record for agents, as an MCP server and as one-shot JSON commands.
//!
//! The tools are specified in `docs/plans/m3-time-tracking.md` and defined once, in `tools.rs`.
//! This program works whether or not the recorder or the viewer is running, and it never opens
//! the screenshot archive.

mod mcp;
mod timefmt;
mod tools;

use std::io::{Read, Write};

use serde_json::{Value, json};

use tools::Ctx;

const AGENT_ENV: &str = "CHRONICLE_AGENT";

const USAGE: &str = "\
chronicle-cli: the Chronicle time record for agents

Usage:
  chronicle-cli [--agent <name>] mcp
      Serve the tools as a Model Context Protocol server over standard input and output.
  chronicle-cli [--agent <name>] call <tool> [json-arguments]
      Run one tool and print its JSON result. Exit code 0, or 1 with {\"error\": \"...\"}.
      Use - as the arguments to read them from standard input.
  chronicle-cli tools
      Print every tool with its description and input schema as JSON.
  chronicle-cli --help | --version

Options:
  --agent <name>   The agent's name: owner of its own entries (owner \"self\") and creator of
                   what it adds. Default: the environment variable CHRONICLE_AGENT. Without
                   either, entries are created as the MCP client's reported name or \"agent\",
                   and owner \"self\" needs the tool's \"agent\" argument.

Examples:
  chronicle-cli call status
  chronicle-cli --agent codex call entry_add \"{\\\"owner\\\":\\\"self\\\",\\\"start\\\":\\\"09:00\\\",\\\"end\\\":\\\"now\\\"}\"
  chronicle-cli call report \"{\\\"range\\\":\\\"this_week\\\"}\"

The environment variable CHRONICLE_HOME moves the data directory (for tests).
";

fn main() {
    let code = run(std::env::args().skip(1).collect());
    // Leave at once: a pending read of standard input would keep the runtime waiting.
    std::process::exit(code);
}

/// Print a line on standard output; a closed pipe is not worth a panic.
fn out(text: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{text}");
    let _ = stdout.flush();
}

fn usage_error(message: &str) -> i32 {
    eprintln!("chronicle-cli: {message}\n\n{USAGE}");
    2
}

fn run(args: Vec<String>) -> i32 {
    let mut agent: Option<String> = None;
    let mut words: Vec<String> = Vec::new();
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--help" | "-h" | "help" if words.is_empty() => {
                out(USAGE);
                return 0;
            }
            "--version" | "-V" if words.is_empty() => {
                out(&format!("chronicle-cli {}", env!("CARGO_PKG_VERSION")));
                return 0;
            }
            "--agent" => match args.next() {
                Some(name) => agent = Some(name),
                None => return usage_error("--agent needs a name"),
            },
            _ => match a.strip_prefix("--agent=") {
                Some(name) => agent = Some(name.to_string()),
                None => words.push(a),
            },
        }
    }
    let agent = agent
        .or_else(|| std::env::var(AGENT_ENV).ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());

    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["mcp"] => match mcp::serve(agent) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("chronicle-cli: {e}");
                1
            }
        },
        ["tools"] => {
            out(&pretty(&tools::describe()));
            0
        }
        ["call", tool] => call(agent, tool, None),
        ["call", tool, arguments] => call(agent, tool, Some(arguments)),
        ["call"] => usage_error("call needs the name of a tool"),
        [] => usage_error("no command given"),
        _ => usage_error(&format!("unknown command: {}", words.join(" "))),
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

/// Run one tool: its JSON result on standard output, or `{"error": ...}` and exit code 1.
fn call(agent: Option<String>, tool: &str, arguments: Option<&str>) -> i32 {
    let result = read_arguments(arguments)
        .and_then(|args| tools::call(&Ctx::from_env(agent, None), tool, &args).map_err(|e| e.0));
    match result {
        Ok(value) => {
            out(&pretty(&value));
            0
        }
        Err(message) => {
            eprintln!("chronicle-cli: {message}");
            out(&pretty(&json!({ "error": message })));
            1
        }
    }
}

fn read_arguments(arguments: Option<&str>) -> Result<Value, String> {
    let text = match arguments {
        None => return Ok(Value::Null),
        Some("-") => {
            let mut text = String::new();
            std::io::stdin()
                .read_to_string(&mut text)
                .map_err(|e| format!("the arguments could not be read from standard input: {e}"))?;
            text
        }
        Some(text) => text.to_string(),
    };
    // Windows PowerShell puts a byte order mark in front of text it pipes to a program.
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(text)
        .map_err(|e| format!("the arguments are not valid JSON ({e}); give one JSON object"))
}
