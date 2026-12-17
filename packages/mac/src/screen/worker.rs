use std::sync::mpsc::{self, RecvTimeoutError, SendError, Sender};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Instant;

use dove_agent::ports::ScreenError;

/// A question for the system, and when whoever asked it stops waiting.
type Job = (Instant, Box<dyn FnOnce() + Send>);

/// The one thread that asks the system for windows and pictures. A question that hangs holds up
/// the ones after it, which give up at their own deadlines, so threads never pile up.
static WORKER: Mutex<Option<Sender<Job>>> = Mutex::new(None);

/// Runs `work` on the screen thread and stops waiting at `by`. Work still waiting its turn at `by`
/// is never started, and a late answer is dropped.
pub(crate) fn within<T: Send + 'static>(
    by: Instant,
    work: impl FnOnce() -> Result<T, ScreenError> + Send + 'static,
) -> Result<T, ScreenError> {
    let left = by
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or(ScreenError::TimedOut)?;
    let (answer, answered) = mpsc::sync_channel(1);
    let job = move || {
        // After a time-out nobody listens, and the answer is meant to be dropped.
        drop(answer.send(work()));
    };
    send((by, Box::new(job)))?;
    answered.recv_timeout(left).map_err(|error| match error {
        RecvTimeoutError::Timeout => ScreenError::TimedOut,
        RecvTimeoutError::Disconnected => ScreenError::Failed,
    })?
}

/// Hands `job` to the screen thread, starting it again when it is gone after a panic.
fn send(job: Job) -> Result<(), ScreenError> {
    let mut worker = WORKER.lock().unwrap_or_else(PoisonError::into_inner);
    let job = match worker.as_ref() {
        Some(sender) => match sender.send(job) {
            Ok(()) => return Ok(()),
            Err(SendError(job)) => job,
        },
        None => job,
    };
    let sender = start()?;
    sender.send(job).map_err(|_| ScreenError::Failed)?;
    *worker = Some(sender);
    Ok(())
}

fn start() -> Result<Sender<Job>, ScreenError> {
    let (sender, jobs) = mpsc::channel::<Job>();
    thread::Builder::new()
        .name("dove-screen".to_owned())
        .spawn(move || {
            for (by, job) in jobs {
                if Instant::now() < by {
                    job();
                }
            }
        })
        .map_err(|_| ScreenError::Failed)?;
    Ok(sender)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use dove_agent::ports::ScreenError;

    use crate::screen::worker::within;

    fn soon(millis: u64) -> Instant {
        Instant::now() + Duration::from_millis(millis)
    }

    #[test]
    fn every_question_is_asked_on_the_same_one_thread() {
        let asker = || within(soon(2000), || Ok(thread::current().id()));
        let first = asker();
        assert!(first.is_ok());
        assert_eq!(asker(), first);
    }

    #[test]
    fn a_question_that_hangs_holds_up_the_next_and_one_past_its_deadline_is_never_asked() {
        let hung = thread::spawn(|| {
            within(soon(50), || {
                thread::sleep(Duration::from_millis(200));
                Ok(())
            })
        });
        thread::sleep(Duration::from_millis(10));
        let asked = Arc::new(AtomicBool::new(false));
        let late = Arc::clone(&asked);
        let waited = within(soon(30), move || {
            late.store(true, Ordering::SeqCst);
            Ok(())
        });
        assert_eq!(waited, Err(ScreenError::TimedOut));
        assert_eq!(hung.join().ok(), Some(Err(ScreenError::TimedOut)));
        assert_eq!(within(soon(2000), || Ok(7)), Ok(7));
        assert!(!asked.load(Ordering::SeqCst));
    }
}
