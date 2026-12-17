use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use dove_contract::live::{ElementId, ElementSeen, Observation, ScreenVersion, WindowSeen};
use dove_contract::run::Role;
use dove_contract::value::{App, AppId, Rect, ShortText, WindowId};
use dove_eyes::desktop::{
    Changes, Desktop, ReadFailed, Running, Seen, Settings, Sight, WatchFailed, start,
};
use tokio::sync::watch;

/// Windows the test sets, reads it counts, the versions it was shown, and a way to tell of a change.
#[derive(Clone, Default)]
struct Fake {
    windows: Arc<Mutex<Vec<WindowSeen>>>,
    elements: Arc<Mutex<Vec<ElementSeen>>>,
    reads: Arc<AtomicUsize>,
    failing: Arc<Mutex<Option<ReadFailed>>>,
    refuse: bool,
    /// How long starting and stopping the watch blocks its thread.
    slow: Duration,
    told: Arc<Mutex<Option<Changes>>>,
    shown: Arc<Mutex<Vec<ScreenVersion>>>,
}

impl Fake {
    fn set(&self, windows: Vec<WindowSeen>) {
        *self.windows.lock().unwrap_or_else(PoisonError::into_inner) = windows;
    }

    fn tell(&self) {
        if let Some(changes) = self
            .told
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            changes.tell();
        }
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }

    fn fail(&self, failed: Option<ReadFailed>) {
        *self.failing.lock().unwrap_or_else(PoisonError::into_inner) = failed;
    }
}

impl Desktop for Fake {
    fn read(&self, _by: Instant) -> Result<Seen, ReadFailed> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if let Some(failed) = *self.failing.lock().unwrap_or_else(PoisonError::into_inner) {
            return Err(failed);
        }
        let windows = self
            .windows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let elements = self
            .elements
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Ok(Seen {
            windows,
            elements,
            whole: true,
        })
    }

    fn watch(&self, changes: Changes) -> Result<Running, WatchFailed> {
        if self.refuse {
            return Err(WatchFailed::Refused);
        }
        std::thread::sleep(self.slow);
        *self.told.lock().unwrap_or_else(PoisonError::into_inner) = Some(changes);
        let slow = self.slow;
        Ok(Running::new(move || std::thread::sleep(slow)))
    }

    fn shown(&self, observation: &Arc<Observation>) {
        self.shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(observation.version);
    }
}

fn window(number: u32, title: &str) -> Result<WindowSeen> {
    Ok(WindowSeen {
        app: App {
            id: AppId::try_from("example.app".to_owned())?,
            name: ShortText::try_from("Editor".to_owned())?,
        },
        window: WindowId::new(number),
        title: Some(ShortText::try_from(title.to_owned())?),
        frame: Rect {
            x_pt: 0,
            y_pt: 0,
            width_pt: 800,
            height_pt: 600,
        },
        focused: number == 1,
    })
}

fn button(label: &str) -> Result<ElementSeen> {
    Ok(ElementSeen {
        id: ElementId::new(7),
        role: Role::Button,
        label: Some(ShortText::try_from(label.to_owned())?),
        frame: Rect {
            x_pt: 10,
            y_pt: 10,
            width_pt: 80,
            height_pt: 24,
        },
        pressable: true,
        focused: false,
        selected: None,
        secret: false,
    })
}

fn paused() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()?)
}

async fn next(seen: &mut watch::Receiver<Arc<Observation>>) -> Result<Arc<Observation>> {
    tokio::time::timeout(Duration::from_secs(1), seen.changed()).await??;
    Ok(Arc::clone(&*seen.borrow_and_update()))
}

const SETTLE: Duration = Duration::from_millis(40);

#[test]
fn the_first_read_is_published_at_once() -> Result<()> {
    paused()?.block_on(async {
        let fake = Fake::default();
        fake.set(vec![window(1, "Draft")?]);
        let (mut seen, eyes) = start(fake.clone(), Settings::default());
        tokio::spawn(eyes.run());
        let first = next(&mut seen).await?;
        ensure!(first.version == ScreenVersion::NONE.next());
        ensure!(first.focused().map(|window| window.window) == Some(WindowId::new(1)));
        Ok(())
    })
}

#[test]
fn a_burst_of_changes_is_read_once_after_it_settles() -> Result<()> {
    paused()?.block_on(async {
        let fake = Fake::default();
        let (mut seen, eyes) = start(fake.clone(), Settings::default());
        tokio::spawn(eyes.run());
        tokio::time::sleep(Duration::from_millis(1)).await;
        let before = fake.reads();

        fake.set(vec![window(1, "Draft 2")?]);
        for _ in 0..5 {
            fake.tell();
            tokio::time::sleep(SETTLE / 5).await;
        }
        let changed = next(&mut seen).await?;
        ensure!(changed.windows.len() == 1);
        tokio::time::sleep(SETTLE * 3).await;
        ensure!(
            fake.reads() == before + 1,
            "reads: {}",
            fake.reads() - before
        );
        Ok(())
    })
}

#[test]
fn the_same_windows_make_no_new_version() -> Result<()> {
    paused()?.block_on(async {
        let fake = Fake::default();
        fake.set(vec![window(1, "Draft")?]);
        let (mut seen, eyes) = start(fake.clone(), Settings::default());
        tokio::spawn(eyes.run());
        next(&mut seen).await?;
        fake.tell();
        tokio::time::sleep(SETTLE * 3).await;
        ensure!(
            !seen.has_changed()?,
            "nothing changed, yet a version was published"
        );
        Ok(())
    })
}

#[test]
fn a_change_nobody_told_of_is_found_on_refresh() -> Result<()> {
    paused()?.block_on(async {
        let fake = Fake::default();
        let (mut seen, eyes) = start(fake.clone(), Settings::default());
        tokio::spawn(eyes.run());
        tokio::time::sleep(Duration::from_millis(1)).await;
        let begun = tokio::time::Instant::now();
        fake.set(vec![window(1, "Draft")?]);
        let found = tokio::time::timeout(Duration::from_secs(3), seen.changed()).await;
        ensure!(found.is_ok());
        let took = begun.elapsed();
        ensure!(took <= Settings::default().refresh + Duration::from_millis(5));
        Ok(())
    })
}

#[test]
fn a_failed_read_keeps_what_was_seen() -> Result<()> {
    paused()?.block_on(async {
        let fake = Fake::default();
        fake.set(vec![window(1, "Draft")?]);
        let (mut seen, eyes) = start(fake.clone(), Settings::default());
        tokio::spawn(eyes.run());
        let first = next(&mut seen).await?;
        fake.fail(Some(ReadFailed::TimedOut));
        fake.set(Vec::new());
        fake.tell();
        tokio::time::sleep(SETTLE * 3).await;
        ensure!(*seen.borrow() == first);
        Ok(())
    })
}

#[test]
fn a_refused_watch_is_an_error() -> Result<()> {
    paused()?.block_on(async {
        let fake = Fake {
            refuse: true,
            ..Fake::default()
        };
        let (_seen, eyes) = start(fake, Settings::default());
        ensure!(eyes.run().await == Err(WatchFailed::Refused));
        Ok(())
    })
}

#[test]
fn the_eyes_stop_once_nobody_looks() -> Result<()> {
    paused()?.block_on(async {
        let (seen, eyes) = start(Fake::default(), Settings::default());
        let running = tokio::spawn(eyes.run());
        drop(seen);
        let ended = tokio::time::timeout(Duration::from_secs(5), running).await??;
        ensure!(ended.is_ok());
        Ok(())
    })
}

#[test]
fn a_change_inside_the_focused_window_is_a_new_version() -> Result<()> {
    paused()?.block_on(async {
        let fake = Fake::default();
        fake.set(vec![window(1, "Draft")?]);
        *fake.elements.lock().unwrap_or_else(PoisonError::into_inner) = vec![button("Send")?];
        let (mut seen, eyes) = start(fake.clone(), Settings::default());
        tokio::spawn(eyes.run());
        let first = next(&mut seen).await?;
        *fake.elements.lock().unwrap_or_else(PoisonError::into_inner) = vec![button("Sent")?];
        fake.tell();
        let second = next(&mut seen).await?;
        ensure!(second.version == first.version.next());
        let label = second
            .element(ElementId::new(7))
            .and_then(|element| element.label.clone());
        ensure!(label.as_ref().map(ShortText::as_str) == Some("Sent"));
        Ok(())
    })
}

#[test]
fn each_version_is_shown_to_the_desktop_before_anyone_sees_it() -> Result<()> {
    paused()?.block_on(async {
        let fake = Fake::default();
        fake.set(vec![window(1, "Draft")?]);
        let (mut seen, eyes) = start(fake.clone(), Settings::default());
        tokio::spawn(eyes.run());
        let first = next(&mut seen).await?;
        fake.set(vec![window(1, "Draft 2")?]);
        fake.tell();
        let second = next(&mut seen).await?;
        let shown = fake
            .shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        ensure!(shown == vec![first.version, second.version], "{shown:?}");
        Ok(())
    })
}

async fn sight_changed(sight: &mut watch::Receiver<Sight>) -> Result<Sight> {
    tokio::time::timeout(Duration::from_secs(1), sight.changed()).await??;
    Ok(*sight.borrow_and_update())
}

#[test]
fn a_read_not_allowed_makes_the_eyes_blind_until_a_read_works() -> Result<()> {
    paused()?.block_on(async {
        let fake = Fake::default();
        fake.fail(Some(ReadFailed::NotAllowed));
        let (seen, eyes) = start(fake.clone(), Settings::default());
        let mut sight = eyes.sight();
        tokio::spawn(eyes.run());
        ensure!(sight_changed(&mut sight).await?.blind);
        ensure!(
            !seen.has_changed()?,
            "nothing was read, yet a version was published"
        );
        fake.fail(None);
        fake.set(vec![window(1, "Draft")?]);
        fake.tell();
        ensure!(!sight_changed(&mut sight).await?.blind);
        Ok(())
    })
}

#[test]
fn a_read_that_timed_out_is_counted_and_tried_again_quietly() -> Result<()> {
    paused()?.block_on(async {
        let fake = Fake::default();
        fake.fail(Some(ReadFailed::TimedOut));
        let (_seen, eyes) = start(fake.clone(), Settings::default());
        let sight = eyes.sight();
        tokio::spawn(eyes.run());
        tokio::time::sleep(SETTLE).await;
        fake.tell();
        tokio::time::sleep(SETTLE * 3).await;
        ensure!(!sight.has_changed()?, "a missed read was told");
        let missed = sight.borrow().missed;
        ensure!(missed == 2 && !sight.borrow().blind, "missed: {missed}");
        Ok(())
    })
}

/// Starting and stopping this fake's watch each block their thread this long.
const SLOW: Duration = Duration::from_millis(400);

fn real() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?)
}

#[test]
fn a_slow_start_of_the_watch_holds_up_no_other_task() -> Result<()> {
    real()?.block_on(async {
        let fake = Fake {
            slow: SLOW,
            ..Fake::default()
        };
        let (_seen, eyes) = start(fake, Settings::default());
        tokio::spawn(eyes.run());
        let begun = std::time::Instant::now();
        tokio::time::sleep(Duration::from_millis(10)).await;
        ensure!(
            begun.elapsed() < SLOW / 2,
            "held up for {:?}",
            begun.elapsed()
        );
        Ok(())
    })
}

#[test]
fn a_slow_stop_of_the_watch_holds_up_no_other_task() -> Result<()> {
    real()?.block_on(async {
        let fake = Fake {
            slow: SLOW,
            ..Fake::default()
        };
        fake.set(vec![window(1, "Draft")?]);
        let settings = Settings {
            refresh: Duration::from_millis(20),
            ..Settings::default()
        };
        let (mut seen, eyes) = start(fake, settings);
        let running = tokio::spawn(eyes.run());
        next(&mut seen).await?;
        drop(seen);
        let begun = std::time::Instant::now();
        tokio::time::sleep(Duration::from_millis(100)).await;
        ensure!(
            begun.elapsed() < SLOW / 2 + Duration::from_millis(100),
            "held up for {:?}",
            begun.elapsed()
        );
        ensure!(
            running.is_finished(),
            "the eyes went on with nobody looking"
        );
        Ok(())
    })
}
