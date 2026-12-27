//! The pipe of the browser extensions' helper: one thread waits for connections, each connection
//! has a reader or a writer thread. Tabs go to the tracker, choices to the focus thread, and the
//! policy of `Shared::site_policy` to every browser when it changes.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::FromRawHandle;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use end_core::browser::{Direction, FromBrowser, Hello, ToBrowser};
use end_core::paths;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};

use crate::focus::FocusMsg;
use crate::log::log;
use crate::shared::{Shared, TrackMsg};
use crate::win::wide;

/// Largest line from a helper; a longer one ends its connection.
const MAX_LINE: u64 = 64 * 1024;

/// The next policy of one browser. Only the latest one matters, so a slow browser holds nobody
/// up and nothing piles up for it.
#[derive(Default)]
struct Outbox {
    state: Mutex<(Option<String>, bool)>,
    changed: Condvar,
}

impl Outbox {
    fn put(&self, line: String) {
        self.state.lock().unwrap().0 = Some(line);
        self.changed.notify_one();
    }

    fn close(&self) {
        self.state.lock().unwrap().1 = true;
        self.changed.notify_one();
    }

    /// The next line to write, `None` when the connection is over.
    fn take(&self) -> Option<String> {
        let mut state = self
            .changed
            .wait_while(self.state.lock().unwrap(), |(line, closed)| {
                line.is_none() && !*closed
            })
            .unwrap();
        if state.1 { None } else { state.0.take() }
    }
}

/// A helper, which is one browser profile with the extension.
struct Connection {
    /// The address of the `Shared` it belongs to, so that tests do not see each other's.
    owner: usize,
    id: String,
    browser: String,
    reads: bool,
    outbox: Option<Arc<Outbox>>,
    /// The last tab of this browser came from here.
    holds_tab: bool,
}

impl Connection {
    fn complete(&self) -> bool {
        self.reads && self.outbox.is_some()
    }
}

static CONNECTIONS: Mutex<Vec<Connection>> = Mutex::new(Vec::new());

fn connections() -> MutexGuard<'static, Vec<Connection>> {
    CONNECTIONS.lock().unwrap_or_else(|e| e.into_inner())
}

fn owner(shared: &Shared) -> usize {
    shared as *const Shared as usize
}

fn policy_line(shared: &Shared) -> String {
    let message = ToBrowser::Policy {
        policy: shared.site_policy(),
    };
    let mut line = serde_json::to_string(&message).unwrap_or_default();
    line.push('\n');
    line
}

/// The accepting thread. It ends with the process.
pub fn run(shared: Arc<Shared>) {
    serve(shared, &paths::browser_pipe_name());
}

/// As [`run`], on the pipe given.
fn serve(shared: Arc<Shared>, pipe: &str) {
    let name = wide(pipe);
    loop {
        // SAFETY: a valid name; the handle is owned by the file made of it, or closed here.
        let client = unsafe {
            let handle = CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                16 * 1024,
                16 * 1024,
                0,
                null(),
            );
            if handle == INVALID_HANDLE_VALUE {
                log(&format!(
                    "browser pipe could not be created ({})",
                    GetLastError()
                ));
                return;
            }
            if ConnectNamedPipe(handle, null_mut()) == 0 && GetLastError() != ERROR_PIPE_CONNECTED {
                // The client went before it was taken.
                CloseHandle(handle);
                continue;
            }
            File::from_raw_handle(handle)
        };
        let shared = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("browser-connection".into())
            .spawn(move || connection(client, &shared));
        if let Err(e) = spawned {
            log(&format!("browser connection not served: {e}"));
        }
    }
}

fn read_line(reader: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    reader.take(MAX_LINE).read_until(b'\n', &mut line).ok()?;
    line.ends_with(b"\n").then_some(line)
}

fn connection(client: File, shared: &Shared) {
    let mut reader = BufReader::new(client);
    let Some(hello) = read_line(&mut reader).and_then(|l| serde_json::from_slice::<Hello>(&l).ok())
    else {
        return;
    };
    match hello.direction {
        Direction::ToRecorder => {
            open(shared, &hello, None);
            while let Some(line) = read_line(&mut reader) {
                // A message of a newer extension is passed over.
                if let Ok(message) = serde_json::from_slice::<FromBrowser>(&line) {
                    received(shared, &hello.connection, message);
                }
            }
        }
        Direction::ToBrowser => {
            let outbox = Arc::new(Outbox::default());
            open(shared, &hello, Some(outbox.clone()));
            let mut pipe = reader.into_inner();
            while let Some(line) = outbox.take() {
                if pipe.write_all(line.as_bytes()).is_err() {
                    break;
                }
            }
        }
    }
    close(shared, &hello.connection);
}

/// One of a helper's two connections is there.
fn open(shared: &Shared, hello: &Hello, outbox: Option<Arc<Outbox>>) {
    let owner = owner(shared);
    let mut all = connections();
    let at = all
        .iter()
        .position(|c| c.owner == owner && c.id == hello.connection)
        .unwrap_or_else(|| {
            all.push(Connection {
                owner,
                id: hello.connection.clone(),
                browser: hello.browser.to_lowercase(),
                reads: false,
                outbox: None,
                holds_tab: false,
            });
            all.len() - 1
        });
    match outbox {
        Some(outbox) => all[at].outbox = Some(outbox),
        None => all[at].reads = true,
    }
    if !all[at].complete() {
        return;
    }
    // Read under the lock of the list, so that a change right now is not lost or overtaken.
    if let Some(outbox) = &all[at].outbox {
        outbox.put(policy_line(shared));
    }
    let browser = all[at].browser.clone();
    let count = all
        .iter()
        .filter(|c| c.owner == owner && c.browser == browser && c.complete())
        .count();
    if count == 1 {
        shared.send_focus(FocusMsg::BrowserConnected(browser.clone()));
        shared.send_track(TrackMsg::Browser {
            browser,
            connected: true,
        });
    }
}

/// Either connection ended: both are over.
fn close(shared: &Shared, id: &str) {
    let owner = owner(shared);
    let mut all = connections();
    let Some(at) = all.iter().position(|c| c.owner == owner && c.id == id) else {
        return;
    };
    let gone = all.remove(at);
    if let Some(outbox) = &gone.outbox {
        outbox.close();
    }
    if !gone.complete() {
        return;
    }
    let browser = gone.browser;
    if gone.holds_tab {
        shared.send_track(TrackMsg::NoTab {
            browser: browser.clone(),
        });
    }
    if !all
        .iter()
        .any(|c| c.owner == owner && c.browser == browser && c.complete())
    {
        shared.send_focus(FocusMsg::BrowserGone(browser.clone()));
        shared.send_track(TrackMsg::Browser {
            browser,
            connected: false,
        });
    }
}

fn received(shared: &Shared, id: &str, message: FromBrowser) {
    let owner = owner(shared);
    let mut all = connections();
    let Some(at) = all.iter().position(|c| c.owner == owner && c.id == id) else {
        return;
    };
    let browser = all[at].browser.clone();
    match message {
        FromBrowser::Tab { title, host } => {
            for (i, c) in all.iter_mut().enumerate() {
                if c.owner == owner && c.browser == browser {
                    c.holds_tab = i == at;
                }
            }
            shared.send_track(TrackMsg::Tab {
                browser,
                title,
                host,
            });
        }
        // Another profile of the browser may have taken the focus already.
        FromBrowser::Blurred => {
            if std::mem::take(&mut all[at].holds_tab) {
                shared.send_track(TrackMsg::NoTab { browser });
            }
        }
        choice => {
            shared.send_focus(FocusMsg::Browser(choice));
        }
    }
}

/// Another policy was set: send it to every connected browser. Does not wait for them.
pub fn push_policy(shared: &Shared) {
    let all = connections();
    let line = policy_line(shared);
    for connection in all.iter().filter(|c| c.owner == owner(shared)) {
        if let Some(outbox) = &connection.outbox {
            outbox.put(line.clone());
        }
    }
}

/// Executable names of the browsers whose extension is connected now.
pub fn connected(shared: &Shared) -> Vec<String> {
    let mut names: Vec<String> = connections()
        .iter()
        .filter(|c| c.owner == owner(shared) && c.complete())
        .map(|c| c.browser.clone())
        .collect();
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    use end_core::Settings;
    use end_core::browser::SitePolicy;
    use end_core::focus::ListMode;

    use super::*;
    use crate::shared::testutil;

    const WAIT: Duration = Duration::from_secs(5);

    fn server() -> (Arc<Shared>, Receiver<TrackMsg>, Receiver<FocusMsg>, String) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let pipe = format!(
            r"\\.\pipe\Endroll.test.{}.{}.browser",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let (shared, _rx, track) = testutil::shared(Settings::default());
        let (tx, focus) = channel();
        shared.install_focus(tx);
        std::thread::spawn({
            let (shared, pipe) = (shared.clone(), pipe.clone());
            move || serve(shared, &pipe)
        });
        (shared, track, focus, pipe)
    }

    fn dial(pipe: &str, id: &str, direction: Direction) -> File {
        let started = Instant::now();
        let mut file = loop {
            match OpenOptions::new().read(true).write(true).open(pipe) {
                Ok(file) => break file,
                Err(e) if started.elapsed() > WAIT => panic!("{e}"),
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        let hello = Hello {
            connection: id.into(),
            direction,
            browser: "chrome.exe".into(),
        };
        writeln!(file, "{}", serde_json::to_string(&hello).unwrap()).unwrap();
        file
    }

    fn helper(pipe: &str, id: &str) -> (File, BufReader<File>) {
        let out = dial(pipe, id, Direction::ToRecorder);
        let back = BufReader::new(dial(pipe, id, Direction::ToBrowser));
        (out, back)
    }

    fn next_policy(back: &mut BufReader<File>) -> SitePolicy {
        let mut line = String::new();
        back.read_line(&mut line).unwrap();
        match serde_json::from_str(&line).unwrap() {
            ToBrowser::Policy { policy } => policy,
            other => panic!("{other:?}"),
        }
    }

    fn say(out: &mut File, message: &FromBrowser) {
        writeln!(out, "{}", serde_json::to_string(message).unwrap()).unwrap();
    }

    fn blocking(site: &str) -> SitePolicy {
        SitePolicy {
            mode: Some(ListMode::Block),
            sites: vec![site.into()],
            ..SitePolicy::default()
        }
    }

    fn tab(title: &str) -> FromBrowser {
        FromBrowser::Tab {
            title: title.into(),
            host: "a.test".into(),
        }
    }

    #[test]
    fn browser_gets_the_policy_on_connect_and_on_every_change() {
        let (shared, track, focus, pipe) = server();
        shared.set_site_policy(blocking("a.test"));
        let (_out, mut back) = helper(&pipe, "one");
        assert_eq!(next_policy(&mut back), blocking("a.test"));
        assert!(matches!(
            focus.recv_timeout(WAIT),
            Ok(FocusMsg::BrowserConnected(b)) if b == "chrome.exe"
        ));
        assert!(matches!(
            track.recv_timeout(WAIT),
            Ok(TrackMsg::Browser {
                connected: true,
                ..
            })
        ));
        assert_eq!(connected(&shared), ["chrome.exe"]);
        shared.set_site_policy(blocking("b.test"));
        assert_eq!(next_policy(&mut back), blocking("b.test"));
    }

    #[test]
    fn browser_profiles_are_two_connections_and_a_vanished_one_is_dropped() {
        let (shared, track, focus, pipe) = server();
        let (mut first, mut first_back) = helper(&pipe, "one");
        next_policy(&mut first_back);
        let (mut second, mut second_back) = helper(&pipe, "two");
        next_policy(&mut second_back);
        assert!(matches!(
            focus.recv_timeout(WAIT),
            Ok(FocusMsg::BrowserConnected(_))
        ));
        track.recv_timeout(WAIT).unwrap();

        say(&mut first, &tab("First"));
        assert!(matches!(
            track.recv_timeout(WAIT),
            Ok(TrackMsg::Tab { title, .. }) if title == "First"
        ));
        say(&mut second, &tab("Second"));
        track.recv_timeout(WAIT).unwrap();
        // The late blur of the profile that lost the focus drops nothing.
        say(&mut first, &FromBrowser::Blurred);
        say(
            &mut first,
            &FromBrowser::Blocked {
                host: "a.test".into(),
            },
        );
        assert!(matches!(
            focus.recv_timeout(WAIT),
            Ok(FocusMsg::Browser(FromBrowser::Blocked { .. }))
        ));
        assert!(track.try_recv().is_err());

        // The helper with the tab goes: no tab, and the browser is still connected.
        drop((second, second_back));
        assert!(matches!(
            track.recv_timeout(WAIT),
            Ok(TrackMsg::NoTab { .. })
        ));
        assert_eq!(connected(&shared), ["chrome.exe"]);

        drop((first, first_back));
        assert!(matches!(
            focus.recv_timeout(WAIT),
            Ok(FocusMsg::BrowserGone(_))
        ));
        assert!(matches!(
            track.recv_timeout(WAIT),
            Ok(TrackMsg::Browser {
                connected: false,
                ..
            })
        ));
        assert!(connected(&shared).is_empty());
    }

    #[test]
    fn browser_that_reads_nothing_does_not_hold_a_change_up() {
        let (shared, _track, focus, pipe) = server();
        let _helper = helper(&pipe, "slow");
        focus.recv_timeout(WAIT).unwrap();
        let started = Instant::now();
        for i in 0..2_000 {
            shared.set_site_policy(blocking(&format!("site-{i}.test")));
        }
        assert!(started.elapsed() < WAIT);
    }

    #[test]
    fn browser_lines_without_hello_or_end_are_refused() {
        let (shared, _track, focus, pipe) = server();
        let mut junk = dial(&pipe, "junk", Direction::ToRecorder);
        let (_out, mut back) = helper(&pipe, "good");
        next_policy(&mut back);
        let _ = junk.write_all(&vec![b'x'; MAX_LINE as usize + 1]);
        assert!(matches!(
            focus.recv_timeout(WAIT),
            Ok(FocusMsg::BrowserConnected(_))
        ));
        assert_eq!(connected(&shared), ["chrome.exe"]);
    }
}
