mod check;
mod keys;
mod open;
mod window;
mod write;

use std::future::Future;
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axuielement::AXUIElement;
use dove_contract::live::{
    Act, ActKind, ElementId, ElementSeen, LaneId, NotSent, Outcome, Refusal, ScreenVersion,
};
use dove_contract::run::Role;
use dove_tools::hands::Executor;

use crate::apps::rules::is_excluded;
use crate::apps::{MacApps, bundle_of};
use crate::desktop::shown::Shown;
use crate::desktop::{Handles, MacDesktop};
use crate::elements::act_from_read;
use crate::elements::press;
use crate::elements::read;
use crate::hands::check::{Fit, by_pointer, failed, outcome, recheck, wheel};
use crate::input::OnMain;
use crate::pointer::person_active;

/// How long one act may take, its look-ups included.
const ACT_WITHIN: Duration = Duration::from_secs(3);

/// The eyes' desktop, and the hands that act through what it read last.
pub fn desktop_and_hands(on_main: OnMain, apps: Arc<MacApps>) -> (MacDesktop, MacHands) {
    let shown = Handles::default();
    let desktop = MacDesktop::sharing(&shown);
    let reach = Reach {
        shown,
        on_main,
        apps,
    };
    (
        desktop,
        MacHands {
            reach: Arc::new(reach),
        },
    )
}

/// Acts through macOS accessibility and key events posted to one app, after checking that what
/// the act names is still what was read.
pub struct MacHands {
    reach: Arc<Reach>,
}

impl std::fmt::Debug for MacHands {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("MacHands")
    }
}

struct Reach {
    shown: Handles,
    on_main: OnMain,
    apps: Arc<MacApps>,
}

impl Executor for MacHands {
    fn run(&self, _lane: LaneId, act: &Act) -> impl Future<Output = Outcome> + Send {
        let reach = Arc::clone(&self.reach);
        let act = act.clone();
        async move {
            let seen = act.seen;
            let by = Instant::now() + ACT_WITHIN;
            match tokio::task::spawn_blocking(move || reach.act(&act, by)).await {
                Ok(result) => outcome(result, seen),
                // The work stopped partway, so it may have acted.
                Err(_) => Outcome::Unanswered,
            }
        }
    }
}

impl Reach {
    fn act(&self, act: &Act, by: Instant) -> Result<(), Outcome> {
        if !axuielement::is_process_trusted() {
            return Err(Outcome::NotSent(NotSent::NotAllowed));
        }
        match &act.kind {
            ActKind::Press { element } => {
                let (ax, was) = self.checked(*element, act.seen, Fit::Placed, by)?;
                by_pointer(person_active, |told| {
                    press::press(&ax, (was.role, was.frame), by, told)
                })
            }
            ActKind::Write { element, text } => {
                let (ax, was) = self.checked(*element, act.seen, Fit::Origin, by)?;
                if was.secret {
                    return Err(Outcome::Refused(Refusal::Secret));
                }
                write::write(&self.on_main, &ax, text, by)
            }
            ActKind::Key { key, modifiers } => keys::key(&self.on_main, *key, *modifiers, by),
            ActKind::Scroll {
                element,
                toward,
                points,
            } => {
                let turn = wheel(*toward, *points).ok_or(Outcome::Invalid)?;
                let (ax, was) = self.checked(*element, act.seen, Fit::Placed, by)?;
                by_pointer(person_active, |told| {
                    press::scroll_over(&ax, was.frame, turn, by, told)
                })
            }
            ActKind::Open { app } => open::open(&self.apps, app, by),
            ActKind::Arrange { window, frame } => {
                let (pid, was) = self.shown().window(*window).map_err(Outcome::NotSent)?;
                window::arrange(pid, was, *frame, by)
            }
        }
    }

    fn shown(&self) -> MutexGuard<'_, Shown<AXUIElement>> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The handle to the element `id`, once read again and found still to be the element shown at
    /// `seen`, in an app that may be touched.
    fn checked(
        &self,
        id: ElementId,
        seen: ScreenVersion,
        fit: Fit,
        by: Instant,
    ) -> Result<(AXUIElement, ElementSeen), Outcome> {
        let (ax, was) = self.shown().element(id, seen).map_err(Outcome::NotSent)?;
        let pid = ax.pid().map_err(|_| Outcome::NotSent(NotSent::Gone))?;
        if bundle_of(pid).is_none_or(|bundle| is_excluded(&bundle)) {
            return Err(Outcome::Refused(Refusal::NeverTouched));
        }
        let now = read::target_now(&ax, was.role == Role::Row, by)
            .map_err(|error| failed(act_from_read(error)))?;
        recheck(&was, now, fit).map_err(Outcome::NotSent)?;
        Ok((ax, was))
    }
}
