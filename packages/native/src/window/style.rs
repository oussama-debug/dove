use objc2_app_kit::{NSWindowCollectionBehavior, NSWindowLevel};

/// Above the menu bar (24) and the status items (25), and below the input method's candidate
/// window (101), so composition stays visible over the island.
const ISLAND_LEVEL: NSWindowLevel = 26;
/// The status item level: above full-screen apps, below the island.
const OVERLAY_LEVEL: NSWindowLevel = 25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The small panel the person types into.
    Island,
    /// The full-display drawing layer, one per display.
    Overlay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub level: NSWindowLevel,
    pub behavior: NSWindowCollectionBehavior,
    pub click_through: bool,
    /// Becomes key only when a click needs it; ours never does, so the panel never takes the keyboard.
    pub key_only_if_needed: bool,
    pub shadow: bool,
}

impl Role {
    #[must_use]
    pub fn style(self) -> Style {
        let behavior = NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle;
        match self {
            Self::Island => Style {
                level: ISLAND_LEVEL,
                behavior,
                click_through: false,
                key_only_if_needed: false,
                shadow: true,
            },
            Self::Overlay => Style {
                level: OVERLAY_LEVEL,
                behavior,
                click_through: true,
                key_only_if_needed: true,
                shadow: false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::{NSWindowCollectionBehavior as Behavior, NSWindowLevel};

    use crate::window::style::Role;

    const MENU_BAR_LEVEL: NSWindowLevel = 24;
    const CANDIDATE_WINDOW_LEVEL: NSWindowLevel = 101;

    #[test]
    fn the_island_sits_above_the_overlays_and_the_menu_bar_and_below_the_candidate_window() {
        let (island, overlay) = (Role::Island.style(), Role::Overlay.style());
        assert!(island.level > overlay.level);
        assert!(overlay.level > MENU_BAR_LEVEL);
        assert!(island.level < CANDIDATE_WINDOW_LEVEL);
    }

    #[test]
    fn both_join_every_space_and_full_screen_apps_and_stay_out_of_window_cycling() {
        for role in [Role::Island, Role::Overlay] {
            let behavior = role.style().behavior;
            assert!(behavior.contains(
                Behavior::CanJoinAllSpaces
                    | Behavior::Stationary
                    | Behavior::FullScreenAuxiliary
                    | Behavior::IgnoresCycle
            ));
            assert!(!behavior.intersects(
                Behavior::MoveToActiveSpace | Behavior::Managed | Behavior::FullScreenPrimary
            ));
        }
    }

    #[test]
    fn only_the_overlay_lets_clicks_through_and_never_takes_the_keyboard() {
        let (island, overlay) = (Role::Island.style(), Role::Overlay.style());
        assert!(overlay.click_through && overlay.key_only_if_needed && !overlay.shadow);
        assert!(!island.click_through && !island.key_only_if_needed && island.shadow);
    }
}
