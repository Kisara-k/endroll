//! Arithmetic on half-open time intervals `[start, end)`.

/// A half-open interval of Unix milliseconds.
pub(crate) type Interval = (i64, i64);

/// The part of `[start, end)` inside `[from, to)`, if it has any length.
pub(crate) fn clip(start: i64, end: i64, from: i64, to: i64) -> Option<Interval> {
    let (s, e) = (start.max(from), end.min(to));
    (e > s).then_some((s, e))
}

/// Sorted, non-overlapping intervals covering the same time as `items`.
pub(crate) fn union(mut items: Vec<Interval>) -> Vec<Interval> {
    items.retain(|(s, e)| e > s);
    items.sort_unstable();
    let mut out: Vec<Interval> = Vec::with_capacity(items.len());
    for (s, e) in items {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}

/// What is left of `piece` after taking `covered` (sorted, non-overlapping) away.
pub(crate) fn subtract(piece: Interval, covered: &[Interval]) -> Vec<Interval> {
    let (mut cur, end) = piece;
    let mut out = Vec::new();
    for &(s, e) in covered {
        if e <= cur {
            continue;
        }
        if s >= end {
            break;
        }
        if s > cur {
            out.push((cur, s));
        }
        cur = cur.max(e);
        if cur >= end {
            break;
        }
    }
    if cur < end {
        out.push((cur, end));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_keeps_only_the_part_inside() {
        assert_eq!(clip(0, 10, 5, 20), Some((5, 10)));
        assert_eq!(clip(0, 30, 5, 20), Some((5, 20)));
        assert_eq!(clip(0, 5, 5, 20), None);
        assert_eq!(clip(7, 7, 5, 20), None);
    }

    #[test]
    fn union_merges_overlapping_and_touching_intervals() {
        assert_eq!(
            union(vec![(20, 30), (0, 10), (5, 12), (12, 15), (40, 40)]),
            vec![(0, 15), (20, 30)]
        );
        assert!(union(vec![]).is_empty());
    }

    #[test]
    fn subtract_leaves_the_uncovered_parts() {
        assert_eq!(subtract((0, 100), &[]), vec![(0, 100)]);
        assert_eq!(
            subtract((0, 100), &[(10, 20), (50, 60)]),
            vec![(0, 10), (20, 50), (60, 100)]
        );
        assert_eq!(subtract((10, 20), &[(0, 15)]), vec![(15, 20)]);
        assert_eq!(subtract((10, 20), &[(15, 30)]), vec![(10, 15)]);
        assert!(subtract((10, 20), &[(0, 30)]).is_empty());
        assert_eq!(subtract((10, 20), &[(0, 5), (30, 40)]), vec![(10, 20)]);
    }
}
