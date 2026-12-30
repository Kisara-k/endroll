//! What was stored last of each window: an exact hash, and a coarse signature for windows that are
//! watched.
//!
//! A picture is compared and recorded in one step before it is queued, so the thread that follows
//! input and the watcher never both queue the same one. A picture that is then lost (replaced,
//! refused, not stored) takes its entry back.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use end_core::storage::Source;

use crate::capture::Frame;

/// Side of the square blocks of the coarse signature, in pixels.
const BLOCK: usize = 8;
/// A block differs noticeably when its channel sums differ by more than this: about one level
/// per channel and pixel.
const NOTICEABLE: u32 = 192;
/// A watched window changed when more blocks than this differ. A blinking caret touches at most 12.
const CHANGED_BLOCKS: usize = 16;

/// What a picture looks like, computed outside the ledger's lock.
pub struct Signature {
    hash: u64,
    width: u32,
    height: u32,
    /// Sums of blue, green and red per block; only where a later look may compare coarsely.
    blocks: Option<Vec<[u16; 3]>>,
}

impl Signature {
    pub fn of(frame: &Frame, with_blocks: bool) -> Self {
        Self {
            hash: xxhash_rust::xxh3::xxh3_64(&frame.bgrx),
            width: frame.width,
            height: frame.height,
            blocks: with_blocks.then(|| block_sums(frame)),
        }
    }

    pub fn hash(&self) -> u64 {
        self.hash
    }
}

fn block_sums(frame: &Frame) -> Vec<[u16; 3]> {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let across = w.div_ceil(BLOCK);
    let mut sums = vec![[0u16; 3]; across * h.div_ceil(BLOCK)];
    for (y, row) in frame.bgrx.chunks_exact((w * 4).max(4)).take(h).enumerate() {
        let line = &mut sums[y / BLOCK * across..][..across];
        for (sum, part) in line.iter_mut().zip(row.chunks(BLOCK * 4)) {
            for px in part.as_chunks::<4>().0 {
                // 64 pixels of 255 fit a u16.
                sum[0] += u16::from(px[0]);
                sum[1] += u16::from(px[1]);
                sum[2] += u16::from(px[2]);
            }
        }
    }
    sums
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// After input: any difference counts (R12).
    Exact,
    /// For a watched window: a small difference, such as a caret, is no change.
    Coarse,
}

fn same(old: &Signature, new: &Signature, rule: Rule) -> bool {
    if (old.width, old.height) != (new.width, new.height) {
        return false;
    }
    if old.hash == new.hash {
        return true;
    }
    match (rule, &old.blocks, &new.blocks) {
        (Rule::Coarse, Some(a), Some(b)) => {
            let differing = a.iter().zip(b).filter(|(a, b)| {
                let apart: u32 = (0..3).map(|i| u32::from(a[i].abs_diff(b[i]))).sum();
                apart > NOTICEABLE
            });
            differing.count() <= CHANGED_BLOCKS
        }
        _ => false,
    }
}

/// Window handle (0 for monitors) and what the picture shows.
type Key = (isize, &'static str);

#[derive(Default)]
pub struct Ledger {
    entries: Mutex<HashMap<Key, Signature>>,
}

impl Ledger {
    fn entries(&self) -> MutexGuard<'_, HashMap<Key, Signature>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Record the picture unless it is the same as the last one of this window. True when it is
    /// new and so is to be stored.
    pub fn record(&self, window: isize, source: Source, picture: Signature, rule: Rule) -> bool {
        let mut entries = self.entries();
        let key = (window, source.as_str());
        if entries
            .get(&key)
            .is_some_and(|old| same(old, &picture, rule))
        {
            return false;
        }
        entries.insert(key, picture);
        true
    }

    /// The picture with this hash is lost. A newer entry stays.
    pub fn take_back(&self, window: isize, source: Source, hash: u64) {
        let mut entries = self.entries();
        let key = (window, source.as_str());
        if entries.get(&key).is_some_and(|e| e.hash == hash) {
            entries.remove(&key);
        }
    }

    /// The next picture counts as new, whatever it shows.
    pub fn forget(&self, window: isize, source: Source) {
        self.entries().remove(&(window, source.as_str()));
    }

    /// Drop the entries of windows that are gone. Monitors (window 0) stay.
    pub fn retain(&self, mut open: impl FnMut(isize) -> bool) {
        self.entries()
            .retain(|(window, _), _| *window == 0 || open(*window));
    }

    pub fn len(&self) -> usize {
        self.entries().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32) -> Frame {
        Frame {
            width,
            height,
            bgrx: vec![255; (width * height * 4) as usize],
        }
    }

    /// Paint a black rectangle.
    fn paint(f: &mut Frame, x: u32, y: u32, w: u32, h: u32) {
        for row in y..y + h {
            let at = ((row * f.width + x) * 4) as usize;
            f.bgrx[at..at + w as usize * 4].fill(0);
        }
    }

    fn record(ledger: &Ledger, window: isize, f: &Frame, rule: Rule) -> bool {
        ledger.record(window, Source::Window, Signature::of(f, true), rule)
    }

    #[test]
    fn ledger_exact_rule_sees_one_byte_and_keys_by_window_and_source() {
        let ledger = Ledger::default();
        let mut f = frame(100, 60);
        assert!(record(&ledger, 1, &f, Rule::Exact));
        assert!(!record(&ledger, 1, &f, Rule::Exact));
        assert!(record(&ledger, 2, &f, Rule::Exact), "another window");
        assert!(ledger.record(1, Source::Screen, Signature::of(&f, false), Rule::Exact));
        f.bgrx[1234] = 254;
        assert!(record(&ledger, 1, &f, Rule::Exact));
    }

    #[test]
    fn ledger_coarse_rule_ignores_a_caret_and_adds_up_against_the_stored_picture() {
        let ledger = Ledger::default();
        let mut f = frame(400, 300);
        assert!(record(&ledger, 1, &f, Rule::Coarse));
        // A caret two pixels wide and 48 high on a scaled display.
        paint(&mut f, 103, 40, 2, 48);
        assert!(!record(&ledger, 1, &f, Rule::Coarse));
        // Sixteen blocks are not enough, seventeen are.
        let mut g = frame(400, 300);
        paint(&mut g, 0, 0, 16 * 8, 8);
        assert!(!record(&ledger, 1, &g, Rule::Coarse));
        paint(&mut g, 16 * 8, 0, 8, 8);
        assert!(record(&ledger, 1, &g, Rule::Coarse));
        // The small change that was ignored did not become the thing to compare with.
        assert!(!record(&ledger, 1, &g, Rule::Coarse));
        // Another size is a change.
        assert!(record(&ledger, 1, &frame(401, 300), Rule::Coarse));
    }

    #[test]
    fn ledger_takes_back_only_its_own_entry_and_drops_closed_windows() {
        let ledger = Ledger::default();
        let (a, mut b) = (frame(32, 32), frame(32, 32));
        paint(&mut b, 0, 0, 1, 1);
        let old = Signature::of(&a, false).hash();
        assert!(record(&ledger, 1, &a, Rule::Exact));
        assert!(record(&ledger, 1, &b, Rule::Exact));
        ledger.take_back(1, Source::Window, old);
        assert!(!record(&ledger, 1, &b, Rule::Exact), "the newer one stays");
        ledger.take_back(1, Source::Window, Signature::of(&b, false).hash());
        assert!(record(&ledger, 1, &b, Rule::Exact));

        assert!(record(&ledger, 0, &a, Rule::Exact));
        assert!(record(&ledger, 2, &a, Rule::Exact));
        ledger.retain(|w| w == 2);
        assert_eq!(ledger.len(), 2, "the monitor and the open window");
    }
}
