//! Time in the video. Every frame has its place on a fixed grid from the first picture on; a picture
//! that did not change is sent again, as OBS Studio does, so that editors get a constant rate.
//! All times are in units of 100 ns, on the clock Windows gives for frames and sound.

pub const SECOND: i64 = 10_000_000;
/// A longer hole in the clock (the computer slept) is left out of the video.
const HOLE: i64 = 2 * SECOND;

pub struct Pace {
    fps: i64,
    start: i64,
    /// Frames placed so far.
    next: i64,
    /// Time cut out for holes.
    skipped: i64,
    last: i64,
}

impl Pace {
    pub fn new(fps: u32, start: i64) -> Self {
        Self {
            fps: i64::from(fps),
            start,
            next: 0,
            skipped: 0,
            last: start,
        }
    }

    /// Where a moment is in the video.
    pub fn place(&self, now: i64) -> i64 {
        now - self.start - self.skipped
    }

    pub fn at(&self, frame: i64) -> i64 {
        frame * SECOND / self.fps
    }

    /// The frames due by `now`, as their places in the video. More than one when the last wait was too
    /// long.
    pub fn due(&mut self, now: i64) -> Vec<i64> {
        if now - self.last > HOLE {
            self.skipped += self.place(now) - self.at(self.next);
        }
        self.last = now;
        let mut due = Vec::new();
        while self.at(self.next) <= self.place(now) {
            due.push(self.at(self.next));
            self.next += 1;
        }
        due
    }

    /// Time until the next frame.
    pub fn wait(&self, now: i64) -> i64 {
        (self.at(self.next) - self.place(now)).max(0)
    }

    pub fn length(&self) -> i64 {
        self.at(self.next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_keep_their_places_also_after_a_late_wake_up() {
        let mut p = Pace::new(30, 500);
        assert_eq!(p.due(500), [0]);
        assert_eq!(p.due(500 + 100_000), [0i64; 0]);
        assert_eq!(p.wait(500 + 100_000), 333_333 - 100_000);
        assert_eq!(p.due(500 + 1_000_000), [333_333, 666_666, 1_000_000]);
        assert_eq!(p.length(), 1_333_333);
    }

    #[test]
    fn an_hour_has_exactly_its_frames() {
        let mut p = Pace::new(60, 0);
        let mut n = 0;
        for t in 0..3600 * 10 {
            n += p.due(t * SECOND / 10).len();
        }
        assert_eq!(n, (3600 * 10 - 1) * 6 + 1);
    }

    #[test]
    fn sleep_is_left_out() {
        let mut p = Pace::new(30, 0);
        p.due(SECOND);
        let before = p.length();
        let woke = 3600 * SECOND;
        assert_eq!(p.due(woke), [before], "one frame, not an hour of them");
        assert_eq!(p.place(woke), before);
        assert_eq!(p.due(woke + SECOND).len(), 30);
    }
}
