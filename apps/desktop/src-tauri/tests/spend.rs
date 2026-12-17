use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dove_agent::ports::{
    Abilities, Busy, CallId, Dollars, Model, ModelError, Outcome, Said, Screen, Session, Turn, Why,
};
use dove_desktop::spend::{FIRST, Metered, SpentError, settled, sound_ms, spent, written};

#[test]
fn no_file_yet_starts_from_the_checks_already_run() {
    let missing = Err(io::Error::from(io::ErrorKind::NotFound));
    assert_eq!(spent(missing).ok(), Some(FIRST));
    assert_eq!(FIRST, Dollars::from_micros(20_000));
}

#[test]
fn the_sum_is_read_back_as_it_was_written() {
    let sum = Dollars::from_micros(1_234_567);
    assert_eq!(spent(Ok(written(sum))).ok(), Some(sum));
    assert_eq!(
        spent(Ok("42\n".to_owned())).ok(),
        Some(Dollars::from_micros(42))
    );
}

#[test]
fn a_file_that_cannot_be_read_or_understood_says_why() {
    let refused = Err(io::Error::from(io::ErrorKind::PermissionDenied));
    assert!(matches!(spent(refused), Err(SpentError::Unread(_))));
    for text in ["about two dollars", ""] {
        assert!(
            matches!(spent(Ok(text.to_owned())), Err(SpentError::Garbled(_))),
            "{text:?}"
        );
    }
}

/// Says each cost as soon as a session opens, as a model reports what a turn cost.
struct Costs(Vec<Said>);

struct Quiet;

impl Session for Quiet {
    fn send(&mut self, _: Turn) -> Result<(), ModelError> {
        Ok(())
    }

    fn settle(&mut self, _: CallId, _: Outcome, _: Option<Screen>) -> Result<(), ModelError> {
        Ok(())
    }

    fn cancel(&mut self) {}
}

impl Model for Costs {
    fn abilities(&self) -> Abilities {
        Abilities {
            sound: None,
            pictures: None,
            corrected_mid_answer: false,
            keeps_history: false,
            connection_lasts: None,
            kept_for: None,
        }
    }

    fn open(&self, hear: Box<dyn Fn(Said) + Send + Sync>) -> Result<Box<dyn Session>, ModelError> {
        for said in &self.0 {
            hear(said.clone());
        }
        Ok(Box::new(Quiet))
    }
}

fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    match fs::remove_dir_all(&folder) {
        Ok(()) | Err(_) => {}
    }
    folder
}

#[test]
fn costs_and_estimates_add_up_and_the_sum_is_there_after_a_restart() {
    let folder = folder("spend-restart");
    let file = folder.join("model-spent");
    let costs = vec![
        Said::Used(Dollars::from_micros(1_500)),
        Said::Estimated(Dollars::from_micros(2_500)),
    ];
    let metered = Metered::new(Box::new(Costs(costs)), file.clone());
    let heard = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&heard);
    let hear = Box::new(move |_: Said| {
        counted.fetch_add(1, Ordering::Relaxed);
    });
    assert!(metered.open(hear).is_ok());
    assert_eq!(
        heard.load(Ordering::Relaxed),
        2,
        "every word still reaches the engine"
    );
    assert_eq!(
        spent(fs::read_to_string(&file)).ok(),
        Some(FIRST.plus(Dollars::from_micros(4_000)))
    );
    assert!(fs::remove_dir_all(folder).is_ok());
}

#[test]
fn a_sum_that_cannot_be_read_still_opens() {
    let folder = folder("spend-unreadable");
    let file = folder.join("model-spent");
    assert!(
        fs::create_dir_all(&file).is_ok(),
        "a folder where the file should be"
    );
    let metered = Metered::new(Box::new(Costs(Vec::new())), file);
    assert!(metered.open(Box::new(|_| {})).is_ok());
    assert!(fs::remove_dir_all(folder).is_ok());
}

#[test]
fn a_sum_that_cannot_be_understood_is_never_written_over() {
    let folder = folder("spend-garbled");
    let file = folder.join("model-spent");
    assert!(fs::create_dir_all(&folder).is_ok());
    assert!(fs::write(&file, "about two dollars").is_ok());
    let costs = vec![Said::Used(Dollars::from_micros(1_500))];
    let metered = Metered::new(Box::new(Costs(costs)), file.clone());
    assert!(metered.open(Box::new(|_| {})).is_ok());
    assert_eq!(
        fs::read_to_string(&file).ok().as_deref(),
        Some("about two dollars")
    );
    assert!(fs::remove_dir_all(folder).is_ok());
}

#[test]
fn sound_is_counted_in_milliseconds_at_its_rate() {
    assert_eq!(sound_ms(1_600, 16_000), 50);
    assert_eq!(sound_ms(32, 16_000), 1);
    assert_eq!(sound_ms(0, 16_000), 0);
    assert_eq!(sound_ms(4_800, 48_000), 50);
    assert_eq!(sound_ms(1_600, 0), 0);
}

#[test]
fn a_plan_not_run_is_traced_by_why_and_a_held_one_apart() {
    let failed = |why| Outcome::Failed { at: 0, why };
    assert_eq!(settled(&failed(Why::Busy(Busy::Acting))), "busy_acting");
    assert_eq!(settled(&failed(Why::Busy(Busy::Paused))), "held_paused");
    assert_eq!(settled(&failed(Why::Changed)), "changed");
    assert_eq!(settled(&Outcome::Done), "done");
}
