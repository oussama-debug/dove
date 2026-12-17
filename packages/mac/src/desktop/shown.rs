use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use dove_contract::live::{ElementId, ElementSeen, NotSent, Observation, ScreenVersion};
use dove_contract::value::{Rect, WindowId};

/// Versions whose elements are kept, to check an act planned on a screen a little older.
const VERSIONS: usize = 8;

/// The versions the eyes published, and the handles of the latest read. Only the eyes number
/// versions; a read anyone makes only freshens the handles, which every act checks again.
#[derive(Debug)]
pub(crate) struct Shown<H> {
    history: VecDeque<Arc<Observation>>,
    handles: HashMap<ElementId, H>,
    places: HashMap<WindowId, (i32, Rect)>,
}

impl<H> Default for Shown<H> {
    fn default() -> Self {
        Self {
            history: VecDeque::from([Arc::new(Observation::empty())]),
            handles: HashMap::new(),
            places: HashMap::new(),
        }
    }
}

impl<H: Clone> Shown<H> {
    /// Keeps a version the eyes published.
    pub(crate) fn published(&mut self, observation: &Arc<Observation>) {
        self.history.push_back(Arc::clone(observation));
        while self.history.len() > VERSIONS {
            self.history.pop_front();
        }
    }

    /// Keeps a read's handle to each element, and the process and frame of each window.
    pub(crate) fn keep(
        &mut self,
        handles: HashMap<ElementId, H>,
        places: HashMap<WindowId, (i32, Rect)>,
    ) {
        self.handles = handles;
        self.places = places;
    }

    /// The element `id` as it showed at `seen`, and the handle to it in the latest read, where an
    /// element keeps its id for as long as it stays in its place.
    pub(crate) fn element(
        &self,
        id: ElementId,
        seen: ScreenVersion,
    ) -> Result<(H, ElementSeen), NotSent> {
        let observation = self
            .history
            .iter()
            .find(|observation| observation.version == seen)
            .ok_or(NotSent::Changed)?;
        let recorded = observation.element(id).ok_or(NotSent::Gone)?;
        let handle = self.handles.get(&id).ok_or(NotSent::Gone)?;
        Ok((handle.clone(), recorded.clone()))
    }

    /// The process and frame of the window `id`, as the latest read showed it.
    pub(crate) fn window(&self, id: WindowId) -> Result<(i32, Rect), NotSent> {
        self.places.get(&id).copied().ok_or(NotSent::Gone)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use dove_contract::live::{ElementId, ElementSeen, NotSent, Observation, ScreenVersion};
    use dove_contract::run::Role;
    use dove_contract::value::{Rect, ShortText, WindowId};

    use crate::desktop::shown::{Shown, VERSIONS};

    const FRAME: Rect = Rect {
        x_pt: 10,
        y_pt: 40,
        width_pt: 120,
        height_pt: 24,
    };

    fn element(id: u32, label: &str) -> ElementSeen {
        ElementSeen {
            id: ElementId::new(id),
            role: Role::Button,
            label: ShortText::try_from(label.to_owned()).ok(),
            frame: FRAME,
            pressable: true,
            focused: false,
            selected: None,
            secret: false,
        }
    }

    fn version(steps: usize) -> ScreenVersion {
        (0..steps).fold(ScreenVersion::NONE, |version, _| version.next())
    }

    fn published(version: ScreenVersion, elements: Vec<ElementSeen>) -> Arc<Observation> {
        Arc::new(Observation {
            version,
            elements,
            ..Observation::empty()
        })
    }

    /// A read that finds `ids`, each with `handle`.
    fn read(shown: &mut Shown<u8>, ids: &[u32], handle: u8) {
        let handles = ids.iter().map(|&id| (ElementId::new(id), handle)).collect();
        shown.keep(handles, HashMap::from([(WindowId::new(1), (77, FRAME))]));
    }

    #[test]
    fn a_version_is_the_one_the_eyes_published_however_many_reads_came_between() {
        let mut shown = Shown::default();
        read(&mut shown, &[1], 1);
        read(&mut shown, &[1], 2);
        let fifth = version(5);
        shown.published(&published(fifth, vec![element(1, "Save")]));
        read(&mut shown, &[1], 3);
        assert_eq!(
            shown.element(ElementId::new(1), fifth),
            Ok((3, element(1, "Save")))
        );
        assert_eq!(
            shown.element(ElementId::new(1), version(1)),
            Err(NotSent::Changed)
        );
    }

    #[test]
    fn an_act_planned_on_an_older_screen_is_checked_against_what_it_showed_then() {
        let mut shown = Shown::default();
        let planned = version(1);
        shown.published(&published(
            planned,
            vec![element(1, "Save"), element(2, "Open")],
        ));
        shown.published(&published(version(2), vec![element(1, "Saved")]));
        read(&mut shown, &[1], 2);
        assert_eq!(
            shown.element(ElementId::new(1), planned),
            Ok((2, element(1, "Save")))
        );
        assert_eq!(
            shown.element(ElementId::new(2), planned),
            Err(NotSent::Gone)
        );
        assert_eq!(
            shown.element(ElementId::new(3), version(2)),
            Err(NotSent::Gone)
        );
    }

    #[test]
    fn a_screen_too_old_to_remember_counts_as_changed() {
        let mut shown = Shown::default();
        read(&mut shown, &[1], 0);
        for step in 1..=VERSIONS + 1 {
            shown.published(&published(version(step), vec![element(1, "Save")]));
        }
        assert_eq!(
            shown.element(ElementId::new(1), version(1)),
            Err(NotSent::Changed)
        );
        assert_eq!(
            shown.element(ElementId::new(1), version(2)),
            Ok((0, element(1, "Save")))
        );
    }

    #[test]
    fn a_window_is_found_with_its_process_only_when_the_latest_read_showed_it() {
        let mut shown = Shown::default();
        read(&mut shown, &[], 0);
        assert_eq!(shown.window(WindowId::new(1)), Ok((77, FRAME)));
        assert_eq!(shown.window(WindowId::new(2)), Err(NotSent::Gone));
    }
}
