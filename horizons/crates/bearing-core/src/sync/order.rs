//! Order as text keys. A key can always be made between two others, so moving
//! one task edits only that task. Row numbers would edit all its neighbours.
use std::collections::HashSet;

const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
/// Keys at either end count up or down in this many leading digits, so adding
/// thousands of tasks to a list does not lengthen them.
const HEAD: usize = 6;

fn digit(key: &[u8], index: usize) -> usize {
    key.get(index)
        .and_then(|c| DIGITS.iter().position(|d| d == c))
        .unwrap_or(0)
}

fn head(key: &str, step: i64) -> Option<Vec<usize>> {
    let number = (0..HEAD).fold(0, |n, i| n * 36 + digit(key.as_bytes(), i) as i64) + step;
    (0 < number && number < 36i64.pow(HEAD as u32)).then(|| {
        (0..HEAD)
            .rev()
            .map(|i| (number / 36i64.pow(i as u32) % 36) as usize)
            .collect()
    })
}

/// A key after `low` and before `high`, which must be in order and distinct.
/// The digits taken from `id` keep keys made apart for the same place distinct.
fn between(low: Option<&str>, high: Option<&str>, id: i64) -> String {
    let ends = match (low, high) {
        (None, None) => Some(vec![18, 0, 0, 0, 0, 0]),
        (Some(low), None) => head(low, 1),
        (None, Some(high)) => head(high, -1),
        _ => None,
    };
    let digits = ends.unwrap_or_else(|| {
        let low = low.unwrap_or("").as_bytes();
        let mut bound = high.map(str::as_bytes);
        let mut digits = Vec::new();
        loop {
            let index = digits.len();
            let a = digit(low, index);
            let b = bound.map_or(36, |high| digit(high, index));
            if b > a + 1 {
                digits.push((a + b) / 2);
                return digits;
            }
            digits.push(a);
            if b > a {
                // Already below the upper bound. Only `low` matters from here.
                bound = None;
            }
        }
    });
    let mut key: String = digits.into_iter().map(|d| DIGITS[d] as char).collect();
    let mut n = id.unsigned_abs();
    for _ in 0..4 {
        // Never end in the lowest digit. Nothing sorts between "a" and "a0".
        key.push(DIGITS[1 + (n % 35) as usize] as char);
        n /= 35;
    }
    key
}

/// Positions of a longest strictly increasing run, skipping missing values.
pub(super) fn ascending<T: Ord>(values: &[Option<T>]) -> HashSet<usize> {
    let mut tails: Vec<usize> = Vec::new();
    let mut before = vec![None; values.len()];
    for (index, value) in values.iter().enumerate() {
        let Some(value) = value else { continue };
        let at = tails.partition_point(|&t| values[t].as_ref().is_some_and(|v| v < value));
        before[index] = at.checked_sub(1).map(|i| tails[i]);
        if at == tails.len() {
            tails.push(index);
        } else {
            tails[at] = index;
        }
    }
    let mut kept = HashSet::new();
    let mut next = tails.last().copied();
    while let Some(index) = next {
        kept.insert(index);
        next = before[index];
    }
    kept
}

/// New keys for the fewest tasks that make the keys follow this order.
pub(super) fn rekey(order: &[(i64, Option<String>)]) -> Vec<(i64, String)> {
    let keys: Vec<_> = order.iter().map(|(_, key)| key.as_deref()).collect();
    let kept = ascending(&keys);
    let mut result = Vec::new();
    let mut start = 0;
    let mut low = None;
    for end in 0..=order.len() {
        if end < order.len() && !kept.contains(&end) {
            continue;
        }
        let high = keys.get(end).copied().flatten();
        fill(&order[start..end], low, high, &mut result);
        low = high;
        start = end + 1;
    }
    result
}

fn fill(
    mut run: &[(i64, Option<String>)],
    low: Option<&str>,
    high: Option<&str>,
    result: &mut Vec<(i64, String)>,
) {
    let (mut low, mut high) = (low.map(str::to_owned), high.map(str::to_owned));
    while !run.is_empty() {
        // Count along an open end. Halve a closed gap, which keeps keys short.
        let middle = match (&low, &high) {
            (_, None) => 0,
            (None, _) => run.len() - 1,
            _ => run.len() / 2,
        };
        let id = run[middle].0;
        let key = between(low.as_deref(), high.as_deref(), id);
        if high.is_none() {
            run = &run[1..];
            low = Some(key.clone());
        } else if low.is_none() {
            run = &run[..middle];
            high = Some(key.clone());
        } else {
            fill(&run[..middle], low.as_deref(), Some(&key), result);
            run = &run[middle + 1..];
            low = Some(key.clone());
        }
        result.push((id, key));
    }
}

/// Row numbers for this order that keep as many current numbers as possible.
pub(super) fn renumber(order: &[(i64, Option<i64>)]) -> Vec<(i64, i64)> {
    let current: Vec<_> = order.iter().map(|(_, number)| *number).collect();
    let kept = ascending(&current);
    let mut result = Vec::new();
    let mut start = 0;
    let mut low = 0;
    for end in 0..=order.len() {
        if end < order.len() && !kept.contains(&end) {
            continue;
        }
        let count = (end - start) as i64;
        let high = current.get(end).copied().flatten();
        let step = match high {
            Some(high) => (high - low) / (count + 1),
            None => 1,
        };
        if count > 0 && step < 1 {
            // No room. Number everything again and leave gaps for next time.
            return (1..)
                .zip(order)
                .map(|(n, (id, _))| (*id, n * 1024))
                .collect();
        }
        for (n, (id, _)) in (1..).zip(&order[start..end]) {
            result.push((*id, low + n * step));
        }
        low = high.unwrap_or(low);
        start = end + 1;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(order: &mut [(i64, Option<String>)]) -> usize {
        let edits = rekey(order);
        for (id, key) in &edits {
            order.iter_mut().find(|(i, _)| i == id).unwrap().1 = Some(key.clone());
        }
        assert!(order.iter().all(|(_, key)| key.is_some()));
        assert!(order.windows(2).all(|w| w[0].1 < w[1].1), "{order:?}");
        edits.len()
    }

    #[test]
    fn moving_one_task_edits_one_key() {
        let mut order: Vec<_> = (1..=200).map(|id| (id, None)).collect();
        assert_eq!(check(&mut order), 200);
        assert_eq!(check(&mut order), 0);
        for (from, to) in [(150, 3), (0, 199), (199, 0), (20, 21), (7, 100)] {
            let task = order.remove(from);
            order.insert(to, task);
            assert_eq!(check(&mut order), 1);
        }
    }

    #[test]
    fn keys_stay_short_and_ordered_under_repeated_inserts() {
        let mut order = vec![(1, None), (2, None)];
        check(&mut order);
        for id in 3..2_000 {
            // Append, prepend and insert at a fixed place.
            let at = [order.len(), 0, 1][id as usize % 3];
            order.insert(at, (id, None));
            assert_eq!(check(&mut order), 1);
        }
        let longest = order.iter().filter_map(|o| o.1.as_ref()).map(String::len);
        assert!(longest.max().unwrap() < 200);
    }

    #[test]
    fn row_numbers_change_only_for_moved_tasks() {
        let rows = |v: &[(i64, i64)]| v.iter().map(|&(id, n)| (id, Some(n))).collect::<Vec<_>>();
        assert!(renumber(&rows(&[(1, 1), (2, 2), (3, 9)])).is_empty());
        assert_eq!(renumber(&[(1, Some(1)), (2, None)]), [(2, 2)]);
        assert_eq!(renumber(&[(1, Some(1)), (2, None), (3, Some(9))]), [(2, 5)]);
        // Swapped neighbours leave no gap, so everything moves apart once.
        let all = renumber(&rows(&[(2, 2), (1, 1), (3, 3)]));
        assert_eq!(all, [(2, 1024), (1, 2048), (3, 3072)]);
        assert_eq!(renumber(&rows(&all)), []);
    }
}
