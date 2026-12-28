//! Sorts the short lists of the room.

use std::cmp::Ordering;

/// Like the `sort_by` of the standard library. That one is made for long lists, and brings 3 KB into the page for every kind of list.
/// The lists here have a few dozen things at most, and are mostly in order already.
pub(crate) fn sort_by<T>(all: &mut [T], order: impl Fn(&T, &T) -> Ordering) {
    for i in 1..all.len() {
        let mut at = i;
        while at > 0 && order(&all[at - 1], &all[at]) == Ordering::Greater {
            all.swap(at - 1, at);
            at -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_sorts_and_what_is_equal_keeps_its_order() {
        for count in 0..40u64 {
            let mut all: Vec<(u64, u64)> = (0..count).map(|i| (crate::pastime::mix(i) % 7, i)).collect();
            let mut same = all.clone();
            super::sort_by(&mut all, |a, b| a.0.cmp(&b.0));
            same.sort_by_key(|a| a.0);
            assert_eq!(same, all);
        }
    }
}
