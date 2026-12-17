use std::collections::{HashMap, VecDeque};

use axuielement::AXUIElement;
use dove_agent::ports::ElementId;
use dove_contract::run::Target;
use dove_contract::value::WindowId;

/// Windows whose reads are kept; past this all are forgotten and read again.
const MOST_WINDOWS: usize = 256;
/// Reads of one window whose handles stay valid, the oldest dropped first. An id the model picked
/// from an earlier read still reaches its element, since the element is compared with what was
/// read just before acting on it.
const MOST_READS: usize = 8;

struct Kept {
    bundle: String,
    reads: VecDeque<HashMap<ElementId, (AXUIElement, Target)>>,
}

/// The handle behind each element id sent, kept per window over its newest reads.
#[derive(Default)]
pub(crate) struct Handles {
    windows: HashMap<WindowId, Kept>,
}

impl Handles {
    /// Starts a new read of `window`.
    pub(crate) fn begin(&mut self, window: WindowId, bundle: &str) {
        if self.windows.len() >= MOST_WINDOWS && !self.windows.contains_key(&window) {
            self.windows.clear();
        }
        let kept = self.windows.entry(window).or_insert_with(|| Kept {
            bundle: bundle.to_owned(),
            reads: VecDeque::new(),
        });
        if kept.reads.len() >= MOST_READS {
            kept.reads.pop_front();
        }
        kept.reads.push_back(HashMap::new());
    }

    /// Adds a handle to the newest read of `window`, starting one if there is none.
    pub(crate) fn add(
        &mut self,
        window: WindowId,
        bundle: &str,
        id: ElementId,
        ax: AXUIElement,
        target: Target,
    ) {
        if !self.windows.contains_key(&window) {
            self.begin(window, bundle);
        }
        if let Some(read) = self
            .windows
            .get_mut(&window)
            .and_then(|kept| kept.reads.back_mut())
        {
            read.insert(id, (ax, target));
        }
    }

    /// The bundle of the app and the handle behind `id`, while one of its window's kept reads holds it.
    pub(crate) fn get(&self, window: WindowId, id: ElementId) -> Option<(&str, &AXUIElement)> {
        let kept = self.windows.get(&window)?;
        kept.reads
            .iter()
            .rev()
            .find_map(|read| read.get(&id))
            .map(|(ax, _)| (kept.bundle.as_str(), ax))
    }

    /// The id already sent for what `window` shows as `target`, newest read first.
    pub(crate) fn find(&self, window: WindowId, target: &Target) -> Option<ElementId> {
        self.windows
            .get(&window)?
            .reads
            .iter()
            .rev()
            .find_map(|read| {
                read.iter()
                    .find(|(_, (_, kept))| kept == target)
                    .map(|(&id, _)| id)
            })
    }
}

#[cfg(test)]
mod tests {
    use axuielement::AXUIElement;
    use dove_agent::ports::ElementId;
    use dove_contract::run::{Role, Target};
    use dove_contract::value::{Rect, WindowId};

    use crate::elements::handles::{Handles, MOST_READS};

    fn field(x_pt: i32) -> Target {
        Target {
            role: Role::TextField,
            label: Some("Search".to_owned()),
            bounds: Rect {
                x_pt,
                y_pt: 10,
                width_pt: 200,
                height_pt: 24,
            },
        }
    }

    type Result<T> = std::result::Result<T, &'static str>;

    fn ours() -> Result<AXUIElement> {
        let pid = i32::try_from(std::process::id()).map_err(|_| "a pid that fits")?;
        AXUIElement::from_pid(pid).ok_or("a handle for this process")
    }

    #[test]
    fn an_id_stays_valid_across_later_reads_of_its_window() -> Result<()> {
        let mut handles = Handles::default();
        let window = WindowId::new(7);
        handles.begin(window, "one");
        handles.add(window, "one", ElementId::new(1), ours()?, field(0));
        handles.begin(window, "one");
        handles.add(window, "one", ElementId::new(2), ours()?, field(0));
        assert!(handles.get(window, ElementId::new(1)).is_some());
        assert_eq!(
            handles
                .get(window, ElementId::new(2))
                .map(|(bundle, _)| bundle),
            Some("one")
        );
        assert!(handles.get(WindowId::new(8), ElementId::new(1)).is_none());
        Ok(())
    }

    #[test]
    fn an_id_is_dropped_after_the_newest_reads() -> Result<()> {
        let mut handles = Handles::default();
        let window = WindowId::new(7);
        handles.begin(window, "one");
        handles.add(window, "one", ElementId::new(1), ours()?, field(0));
        for _ in 1..MOST_READS {
            handles.begin(window, "one");
        }
        assert!(handles.get(window, ElementId::new(1)).is_some());
        handles.begin(window, "one");
        assert!(handles.get(window, ElementId::new(1)).is_none());
        Ok(())
    }

    #[test]
    fn adding_to_a_read_keeps_what_it_held() -> Result<()> {
        let mut handles = Handles::default();
        let window = WindowId::new(3);
        handles.add(window, "one", ElementId::new(1), ours()?, field(0));
        handles.add(window, "one", ElementId::new(2), ours()?, field(0));
        assert!(handles.get(window, ElementId::new(1)).is_some());
        assert!(handles.get(window, ElementId::new(2)).is_some());
        Ok(())
    }

    #[test]
    fn the_field_read_again_with_the_keyboard_keeps_the_id_it_was_listed_with() -> Result<()> {
        let mut handles = Handles::default();
        let window = WindowId::new(5);
        handles.begin(window, "one");
        handles.add(window, "one", ElementId::new(1), ours()?, field(0));
        handles.add(window, "one", ElementId::new(2), ours()?, field(300));
        handles.begin(window, "one");
        handles.add(window, "one", ElementId::new(3), ours()?, field(600));
        assert_eq!(handles.find(window, &field(0)), Some(ElementId::new(1)));
        assert_eq!(handles.find(window, &field(600)), Some(ElementId::new(3)));
        assert_eq!(handles.find(window, &field(900)), None);
        assert_eq!(handles.find(WindowId::new(6), &field(0)), None);
        Ok(())
    }
}
