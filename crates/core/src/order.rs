//! Where a tab lands when it moves in the sidebar. A window keeps all its
//! tabs in one list, favorites first and then each space's tabs; the list's
//! order is the sidebar's.

/// The index at which a moved item goes back into `items`, which no longer
/// holds it: in place of the item `before` matches, which moves down, or
/// else at the top of its group, the first item `in_group` matches, or at
/// the end when the group is empty.
pub fn landing<T>(items: &[T], before: impl Fn(&T) -> bool, in_group: impl Fn(&T) -> bool) -> usize {
    items
        .iter()
        .position(before)
        .or_else(|| items.iter().position(in_group))
        .unwrap_or(items.len())
}

/// The longest run of items `before` and `after` keep in the same order:
/// what stayed in place when the others moved. Both hold the same items,
/// each once.
pub fn longest_common_run<T: PartialEq + Copy>(before: &[T], after: &[T]) -> Vec<T> {
    // Lengths of the longest common runs of the tails, then the way back.
    let (rows, columns) = (before.len(), after.len());
    let mut lengths = vec![vec![0usize; columns + 1]; rows + 1];
    for row in (0..rows).rev() {
        for column in (0..columns).rev() {
            lengths[row][column] = if before[row] == after[column] {
                lengths[row + 1][column + 1] + 1
            } else {
                lengths[row + 1][column].max(lengths[row][column + 1])
            };
        }
    }
    let (mut row, mut column) = (0, 0);
    let mut run = Vec::with_capacity(lengths[0][0]);
    while row < rows && column < columns {
        if before[row] == after[column] {
            run.push(before[row]);
            row += 1;
            column += 1;
        } else if lengths[row + 1][column] >= lengths[row][column + 1] {
            row += 1;
        } else {
            column += 1;
        }
    }
    run
}

#[cfg(test)]
mod tests {
    use super::{landing, longest_common_run};

    #[test]
    fn only_the_dragged_tab_moved() {
        // 4 dragged to the top: the others only shifted down.
        assert_eq!(longest_common_run(&[1, 2, 3, 4], &[4, 1, 2, 3]), [1, 2, 3]);
        // 1 dragged to the bottom.
        assert_eq!(longest_common_run(&[1, 2, 3, 4], &[2, 3, 4, 1]), [2, 3, 4]);
        assert_eq!(longest_common_run(&[1, 2, 3], &[1, 2, 3]), [1, 2, 3]);
        assert_eq!(longest_common_run::<u64>(&[], &[]), Vec::<u64>::new());
    }

    /// A tab: its id and its space, 0 for the favorites.
    type Tab = (u64, u64);

    /// Moves `id` before `before`, or to the top of `space`, as the sidebar does.
    fn moved(mut tabs: Vec<Tab>, id: u64, space: u64, before: Option<u64>) -> Vec<Tab> {
        let from = tabs.iter().position(|tab| tab.0 == id).unwrap();
        let mut tab = tabs.remove(from);
        tab.1 = space;
        let at = landing(&tabs, |other| Some(other.0) == before, |other| other.1 == space);
        tabs.insert(at, tab);
        tabs
    }

    fn ids(tabs: &[Tab]) -> Vec<u64> {
        tabs.iter().map(|tab| tab.0).collect()
    }

    #[test]
    fn a_tab_takes_the_place_of_the_one_it_is_dropped_on() {
        let tabs = vec![(1, 0), (2, 1), (3, 1), (4, 1)];
        assert_eq!(ids(&moved(tabs.clone(), 4, 1, Some(2))), [1, 4, 2, 3]);
        assert_eq!(ids(&moved(tabs, 2, 1, Some(4))), [1, 3, 2, 4]);
    }

    #[test]
    fn a_tab_sent_to_a_space_goes_to_its_top() {
        let tabs = vec![(1, 0), (2, 1), (3, 1), (4, 2), (5, 2)];
        let after = moved(tabs, 2, 2, None);
        assert_eq!(ids(&after), [1, 3, 2, 4, 5]);
        assert_eq!(after[2], (2, 2));
    }

    #[test]
    fn an_empty_space_takes_a_tab_at_the_end() {
        let tabs = vec![(1, 0), (2, 1)];
        assert_eq!(moved(tabs, 2, 7, None), [(1, 0), (2, 7)]);
    }

    #[test]
    fn a_missing_target_falls_back_to_the_top_of_the_space() {
        let tabs = vec![(2, 1), (3, 1)];
        assert_eq!(ids(&moved(tabs, 3, 1, Some(99))), [3, 2]);
    }
}
