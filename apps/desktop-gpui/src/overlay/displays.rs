//! One overlay per display, kept in step as displays come, go and change.

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub close: Vec<u64>,
    pub open: Vec<u64>,
}

/// What to close and open so each present display has exactly one overlay. A changed display's
/// overlay is rebuilt, so it takes the display's new size and refresh rate.
pub fn plan(open: &[u64], present: &[u64], changed: Option<u64>) -> Plan {
    let rebuilt = |id: &u64| changed == Some(*id);
    let mut wanted = Vec::with_capacity(present.len());
    for id in present {
        if !wanted.contains(id) {
            wanted.push(*id);
        }
    }
    Plan {
        close: open
            .iter()
            .copied()
            .filter(|id| !wanted.contains(id) || rebuilt(id))
            .collect(),
        open: wanted
            .into_iter()
            .filter(|id| !open.contains(id) || rebuilt(id))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use crate::overlay::displays::{Plan, plan};

    #[test]
    fn at_start_every_display_gets_an_overlay() {
        let expected = Plan {
            close: vec![],
            open: vec![1, 2],
        };
        assert_eq!(plan(&[], &[1, 2], None), expected);
    }

    #[test]
    fn a_removed_display_loses_its_overlay_and_an_added_one_gains_one() {
        let expected = Plan {
            close: vec![2],
            open: vec![3],
        };
        assert_eq!(plan(&[1, 2], &[1, 3], None), expected);
    }

    #[test]
    fn a_changed_display_has_its_overlay_rebuilt_and_the_others_stay() {
        let expected = Plan {
            close: vec![2],
            open: vec![2],
        };
        assert_eq!(plan(&[1, 2], &[1, 2], Some(2)), expected);
    }

    #[test]
    fn nothing_changes_when_the_displays_are_the_same() {
        assert_eq!(plan(&[1, 2], &[2, 1], None), Plan::default());
    }

    #[test]
    fn a_display_listed_twice_still_gets_one_overlay() {
        let expected = Plan {
            close: vec![],
            open: vec![7],
        };
        assert_eq!(plan(&[], &[7, 7], None), expected);
    }

    #[test]
    fn a_change_on_a_display_without_an_overlay_opens_one_only() {
        let expected = Plan {
            close: vec![],
            open: vec![4],
        };
        assert_eq!(plan(&[], &[4], Some(4)), expected);
    }
}
