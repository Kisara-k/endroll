//! When a break is suggested: time worked since the last one. Pure.

/// Lengths in milliseconds; `every_ms: None` is off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rule {
    pub every_ms: Option<i64>,
    pub break_ms: i64,
}

/// What "10 more minutes" adds.
pub const POSTPONE_MS: i64 = 600_000;

/// Counts work. Time away or on a break of at least the break's length starts the count again.
#[derive(Debug, Default)]
pub struct BreakClock {
    rule: Rule,
    /// Worked before `since`.
    worked: i64,
    /// Working from then on.
    since: Option<i64>,
    /// Not working from then on.
    rest: Option<i64>,
    /// The work time at which the next suggestion is due, after "10 more minutes" or a skip.
    next: Option<i64>,
}

impl BreakClock {
    /// Another rule (a session began or ended, or the settings changed); what was worked stays.
    pub fn set_rule(&mut self, rule: Rule, _now: i64) {
        if rule.every_ms != self.rule.every_ms {
            self.next = None;
        }
        self.rule = rule;
    }

    /// Work goes on from `ts` (activity that is no break).
    pub fn working(&mut self, ts: i64) {
        if self.since.is_some() {
            return;
        }
        if self.rested(ts) {
            self.worked = 0;
            self.next = None;
        }
        self.rest = None;
        self.since = Some(ts);
    }

    /// Not working from `ts`: away, or activity of a break project.
    pub fn resting(&mut self, ts: i64) {
        if let Some(since) = self.since.take() {
            self.worked += (ts - since).max(0);
        }
        self.rest.get_or_insert(ts);
    }

    /// A break was taken: count from here.
    pub fn taken(&mut self, now: i64) {
        self.worked = 0;
        self.next = None;
        self.since = self.since.map(|_| now);
    }

    /// "10 more minutes", or this one is skipped.
    pub fn postpone(&mut self, now: i64) {
        self.next = Some(self.worked_ms(now) + POSTPONE_MS);
    }

    pub fn skip(&mut self, now: i64) {
        self.next = self.rule.every_ms.map(|every| self.worked_ms(now) + every);
    }

    /// When the suggestion is due if work goes on; `None` when off or not working.
    pub fn due(&self) -> Option<i64> {
        let every = self.rule.every_ms?;
        let left = self.next.unwrap_or(every) - self.worked;
        Some(self.since? + left.max(0))
    }

    pub fn worked_ms(&self, now: i64) -> i64 {
        if self.rested(now) {
            return 0;
        }
        self.worked + self.since.map_or(0, |since| (now - since).max(0))
    }

    /// The rest that goes on at `now` is as long as a break.
    fn rested(&self, now: i64) -> bool {
        self.rule.break_ms > 0
            && self
                .rest
                .is_some_and(|from| now - from >= self.rule.break_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: i64 = 60_000;

    fn clock() -> BreakClock {
        let mut c = BreakClock::default();
        c.set_rule(
            Rule {
                every_ms: Some(50 * M),
                break_ms: 10 * M,
            },
            0,
        );
        c
    }

    #[test]
    fn break_is_due_after_the_work_time_and_short_rests_do_not_count() {
        let mut c = clock();
        assert_eq!(c.due(), None, "not working");
        c.working(0);
        assert_eq!(c.due(), Some(50 * M));
        c.resting(20 * M);
        assert_eq!(c.due(), None);
        c.working(29 * M);
        c.working(35 * M);
        assert_eq!(c.due(), Some(59 * M), "the 9 minutes away are no work");
        assert_eq!(c.worked_ms(39 * M), 30 * M);
    }

    #[test]
    fn break_length_of_rest_or_a_break_taken_starts_again() {
        let mut c = clock();
        c.working(0);
        c.resting(30 * M);
        c.resting(35 * M);
        assert_eq!(c.worked_ms(40 * M), 0, "from the first of them");
        c.working(40 * M);
        assert_eq!(c.due(), Some(90 * M));
        c.taken(60 * M);
        assert_eq!(c.due(), Some(110 * M));
        assert_eq!(c.worked_ms(60 * M), 0);
    }

    #[test]
    fn break_postponed_or_skipped_keeps_the_time_worked() {
        let mut c = clock();
        c.working(0);
        c.postpone(50 * M);
        assert_eq!(c.due(), Some(60 * M));
        c.postpone(60 * M);
        assert_eq!(c.due(), Some(70 * M), "again as often as wanted");
        c.skip(70 * M);
        assert_eq!(c.due(), Some(120 * M));
        assert_eq!(c.worked_ms(70 * M), 70 * M);
    }

    #[test]
    fn break_rule_changes_keep_what_was_worked_and_off_is_never_due() {
        let mut c = clock();
        c.working(0);
        c.set_rule(
            Rule {
                every_ms: None,
                break_ms: 10 * M,
            },
            30 * M,
        );
        assert_eq!(c.due(), None);
        c.set_rule(
            Rule {
                every_ms: Some(25 * M),
                break_ms: 5 * M,
            },
            30 * M,
        );
        assert_eq!(c.due(), Some(25 * M), "already over");
        assert_eq!(c.worked_ms(30 * M), 30 * M);
    }
}
