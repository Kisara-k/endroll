//! The sound of one application and the programs it started, after wcap's process loopback (public
//! domain). A thread of its own empties Windows' buffer at once; [`Track`] turns the pieces into one
//! unbroken track that starts with the first frame.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{BLOB, COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Threading::{
    AvSetMmThreadCharacteristicsW, CreateEventW, WaitForSingleObject,
};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{Interface, Ref, Result, implement, w};

use crate::pace::SECOND;

pub const RATE: i64 = 48_000;
pub const CHANNELS: usize = 2;
/// Bytes of one moment in all channels.
pub const BLOCK: usize = CHANNELS * 2;

/// Sound that starts at the moment `at`, counted in samples from the start of the video.
#[derive(Debug, PartialEq)]
pub struct Block {
    pub at: i64,
    pub samples: Vec<i16>,
}

pub fn time_of(samples: i64) -> i64 {
    samples * SECOND / RATE
}

pub fn samples_in(time: i64) -> i64 {
    time * RATE / SECOND
}

/// Differences up to this are the clocks' jitter: the sound goes on without a cut.
const JITTER: i64 = RATE / 50;
/// Silence is filled in once the sound is this far behind: the file needs both tracks to go on.
const BEHIND: i64 = RATE / 4;

/// The end of the track so far.
#[derive(Default)]
pub struct Track {
    end: i64,
}

impl Track {
    fn silence(&mut self, until: i64) -> Block {
        let block = Block {
            at: self.end,
            samples: vec![0; (until - self.end) as usize * CHANNELS],
        };
        self.end = until;
        block
    }

    /// Add sound that was heard at `at`.
    pub fn add(&mut self, at: i64, mut samples: Vec<i16>) -> Vec<Block> {
        let mut out = Vec::new();
        let ahead = at - self.end;
        if ahead > JITTER {
            out.push(self.silence(at));
        } else if ahead < -JITTER || self.end == 0 && ahead < 0 {
            // Before the video, or where silence was filled in already.
            let known = (-ahead) as usize * CHANNELS;
            if known >= samples.len() {
                return out;
            }
            samples.drain(..known);
        }
        let block = Block {
            at: self.end,
            samples,
        };
        self.end += (block.samples.len() / CHANNELS) as i64;
        if !block.samples.is_empty() {
            out.push(block);
        }
        out
    }

    /// Silence when nothing has come for a while; an application without sound sends nothing.
    pub fn keep_up(&mut self, now: i64) -> Option<Block> {
        (now - self.end > BEHIND).then(|| self.silence(now - BEHIND / 2))
    }

    /// Up to the end of the video.
    pub fn close(&mut self, end: i64) -> Option<Block> {
        (end > self.end).then(|| self.silence(end))
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Ready(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

fn client(pid: u32) -> Result<IAudioClient> {
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        ..Default::default()
    };
    params.Anonymous.ProcessLoopbackParams = AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
        TargetProcessId: pid,
        ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
    };
    // Never dropped: it points to the structure above, which is not the system's to free.
    let mut variant = std::mem::ManuallyDrop::new(PROPVARIANT::default());
    // SAFETY: the blob outlives the activation, which is waited for.
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB {
            cbSize: size_of_val(&params) as u32,
            pBlobData: (&raw mut params).cast(),
        };
        let (tx, rx) = channel();
        let handler: IActivateAudioInterfaceCompletionHandler = Ready(tx).into();
        let asked = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*variant),
            &handler,
        )?;
        let _ = rx.recv();
        let (mut code, mut made) = (windows::core::HRESULT(0), None);
        asked.GetActivateResult(&mut code, &mut made)?;
        code.ok()?;
        let client: IAudioClient = made.ok_or_else(windows::core::Error::empty)?.cast()?;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            SECOND,
            0,
            &WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: CHANNELS as u16,
                nSamplesPerSec: RATE as u32,
                nAvgBytesPerSec: RATE as u32 * BLOCK as u32,
                nBlockAlign: BLOCK as u16,
                wBitsPerSample: 16,
                cbSize: 0,
            },
            None,
        )?;
        Ok(client)
    }
}

/// A piece as Windows gave it, with its time on the clock of the frames.
pub type Piece = (i64, Vec<i16>);

pub struct Listener {
    pub pieces: Receiver<Piece>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    pub fn start(pid: u32) -> std::result::Result<Self, String> {
        let (tx, pieces) = channel();
        let (ready_tx, ready) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::Builder::new()
            .name("sound".into())
            .spawn({
                let stop = stop.clone();
                move || listen(pid, &tx, &ready_tx, &stop)
            })
            .map_err(|e| e.to_string())?;
        ready
            .recv_timeout(Duration::from_secs(3))
            .map_err(|_| "Windows did not answer".to_string())??;
        Ok(Self {
            pieces,
            stop,
            thread: Some(thread),
        })
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(
    pid: u32,
    out: &Sender<Piece>,
    ready: &Sender<std::result::Result<(), String>>,
    stop: &AtomicBool,
) {
    // SAFETY: every pointer Windows gives is read before the buffer is released.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let start = || -> Result<(IAudioClient, IAudioCaptureClient, HANDLE)> {
            let client = client(pid)?;
            let event = CreateEventW(None, false, false, None)?;
            client.SetEventHandle(event)?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok((client, capture, event))
        };
        let (client, capture, event) = match start() {
            Ok(all) => all,
            Err(e) => {
                let _ = ready.send(Err(e.to_string()));
                return;
            }
        };
        let _ = ready.send(Ok(()));
        let mut task = 0;
        let _ = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task);
        while !stop.load(Ordering::Relaxed) {
            if WaitForSingleObject(event, 200) != WAIT_OBJECT_0 {
                continue;
            }
            loop {
                let (mut data, mut n, mut flags, mut time) = (std::ptr::null_mut(), 0, 0, 0u64);
                if capture
                    .GetBuffer(&mut data, &mut n, &mut flags, None, Some(&mut time))
                    .is_err()
                    || n == 0
                {
                    break;
                }
                let len = n as usize * CHANNELS;
                let samples = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    vec![0; len]
                } else {
                    std::slice::from_raw_parts(data.cast::<i16>(), len).to_vec()
                };
                let _ = capture.ReleaseBuffer(n);
                if out.send((time as i64, samples)).is_err() {
                    break;
                }
            }
        }
        let _ = client.Stop();
        let _ = CloseHandle(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize) -> Vec<i16> {
        vec![7; n * CHANNELS]
    }

    /// The blocks follow each other without a hole.
    fn joined(blocks: &[Block]) -> Vec<i16> {
        let mut all = Vec::new();
        for b in blocks {
            assert_eq!(b.at as usize * CHANNELS, all.len());
            all.extend(&b.samples);
        }
        all
    }

    #[test]
    fn sound_before_the_first_frame_is_cut_and_jitter_is_not() {
        let mut t = Track::default();
        assert!(t.add(-480, tone(480)).is_empty());
        let mut all = t.add(-100, tone(480));
        all.extend(t.add(380 + 5, tone(480)));
        all.extend(t.add(860 - 5, tone(480)));
        assert_eq!(joined(&all), tone(380 + 960));
    }

    #[test]
    fn a_pause_becomes_silence_and_sound_that_comes_late_loses_only_what_was_filled() {
        let mut t = Track::default();
        let mut all = t.add(0, tone(480));
        assert!(t.keep_up(480 + BEHIND).is_none());
        all.extend(t.keep_up(48_000));
        let filled = 48_000 - BEHIND / 2;
        assert_eq!(t.end, filled);
        all.extend(t.add(filled - 2_000, tone(4_800)));
        assert_eq!(t.end, filled + 2_800);
        all.extend(t.add(60_000, tone(480)));
        all.extend(t.close(61_000));
        assert_eq!(joined(&all).len(), 61_000 * CHANNELS);
        assert!(t.close(61_000).is_none());
    }
}
