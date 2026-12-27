//! Messages in both directions. Each direction has its own pipe connection and a thread that
//! blocks on reading; the only waiting with a timer is for a recorder that is not there, as
//! Windows can not be asked to tell when a pipe name appears: after 250 ms, then twice as long
//! each time, up to every 5 s.

use std::collections::hash_map::RandomState;
use std::fs::{File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use end_core::browser::{Direction, Hello, ToBrowser};

/// Largest message of the extension; the recorder takes no longer line.
pub const MAX_IN: usize = 64 * 1024 - 1;
/// Browsers take no longer message from a host.
pub const MAX_OUT: usize = 1024 * 1024;

const FIRST_WAIT: Duration = Duration::from_millis(250);
const LONGEST_WAIT: Duration = Duration::from_secs(5);
const ERROR_PIPE_BUSY: i32 = 231;

/// One native message: a length of four bytes and that much JSON. `None` at the end of the input
/// and for a length no message has.
pub fn read_message(input: &mut impl Read) -> Option<Vec<u8>> {
    let mut length = [0u8; 4];
    input.read_exact(&mut length).ok()?;
    let length = u32::from_ne_bytes(length) as usize;
    if length > MAX_IN {
        return None;
    }
    let mut message = vec![0; length];
    input.read_exact(&mut message).ok()?;
    Some(message)
}

pub fn write_message(output: &mut impl Write, message: &[u8]) -> io::Result<()> {
    let length = u32::try_from(message.len()).map_err(io::Error::other)?;
    output.write_all(&length.to_ne_bytes())?;
    output.write_all(message)?;
    output.flush()
}

/// The message as one line. JSON has line breaks only between its parts.
fn line(mut message: Vec<u8>) -> Vec<u8> {
    for byte in &mut message {
        if matches!(byte, b'\n' | b'\r') {
            *byte = b' ';
        }
    }
    message.push(b'\n');
    message
}

/// Random enough to tell the helpers of one computer apart.
fn connection_id() -> String {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    format!("{:016x}", hasher.finish())
}

fn dial(pipe: &str, hello: &Hello) -> io::Result<File> {
    let mut busy = 0;
    let mut file = loop {
        match OpenOptions::new().read(true).write(true).open(pipe) {
            Ok(file) => break file,
            // The recorder is just taking another connection.
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && busy < 100 => {
                busy += 1;
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e),
        }
    };
    let mut greeting = serde_json::to_vec(hello)?;
    greeting.push(b'\n');
    file.write_all(&greeting)?;
    Ok(file)
}

fn dial_both(pipe: &str, browser: &str) -> io::Result<(File, File)> {
    let mut hello = Hello {
        connection: connection_id(),
        direction: Direction::ToRecorder,
        browser: browser.into(),
    };
    let to_recorder = dial(pipe, &hello)?;
    hello.direction = Direction::ToBrowser;
    Ok((to_recorder, dial(pipe, &hello)?))
}

/// Pass messages on until the input ends, which is when the browser closes it.
pub fn run(pipe: &str, browser: &str, mut input: impl Read, output: impl Write + Send + 'static) {
    let recorder: Arc<Mutex<Option<File>>> = Arc::default();
    std::thread::spawn({
        let (pipe, browser) = (pipe.to_owned(), browser.to_owned());
        let recorder = recorder.clone();
        move || from_recorder(&pipe, &browser, &recorder, output)
    });
    while let Some(message) = read_message(&mut input) {
        // Without a recorder a message is dropped: the extension says its tab again when a
        // policy arrives.
        let mut recorder = recorder.lock().unwrap();
        if let Some(pipe) = recorder.as_mut()
            && pipe.write_all(&line(message)).is_err()
        {
            *recorder = None;
        }
    }
}

/// Connects, and passes the recorder's lines to the browser; connects again when they end.
fn from_recorder(
    pipe: &str,
    browser: &str,
    recorder: &Mutex<Option<File>>,
    mut output: impl Write,
) {
    let gone = serde_json::to_vec(&ToBrowser::RecorderGone).unwrap_or_default();
    let mut wait = FIRST_WAIT;
    let mut told = false;
    loop {
        let Ok((to_recorder, to_browser)) = dial_both(pipe, browser) else {
            if !told {
                told = true;
                if write_message(&mut output, &gone).is_err() {
                    return;
                }
            }
            std::thread::sleep(wait);
            wait = (wait * 2).min(LONGEST_WAIT);
            continue;
        };
        *recorder.lock().unwrap() = Some(to_recorder);
        for text in BufReader::new(to_browser).split(b'\n') {
            let Ok(text) = text else { break };
            if text.len() > MAX_OUT {
                continue;
            }
            if write_message(&mut output, &text).is_err() {
                return;
            }
        }
        *recorder.lock().unwrap() = None;
        if write_message(&mut output, &gone).is_err() {
            return;
        }
        told = true;
        wait = FIRST_WAIT;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_framing_round_trips_and_refuses_what_is_no_message() {
        let mut wire = Vec::new();
        write_message(&mut wire, b"{\"type\":\n\"blurred\"}").unwrap();
        write_message(&mut wire, b"{}").unwrap();
        let mut input = wire.as_slice();
        let first = read_message(&mut input).unwrap();
        assert_eq!(line(first), b"{\"type\": \"blurred\"}\n");
        assert_eq!(read_message(&mut input).unwrap(), b"{}");
        assert_eq!(read_message(&mut input), None);
        // Cut off, and longer than any message.
        assert_eq!(read_message(&mut &wire[..6]), None);
        assert_eq!(read_message(&mut u32::MAX.to_ne_bytes().as_slice()), None);
    }
}
