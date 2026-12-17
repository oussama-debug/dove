//! The one way the run waits for an app's page: typed, spoken, after a plan and for a step alike.
//! Preparing never waits inside the call; the run asks again on a timed wake instead.

use std::time::{Duration, Instant};

use dove_contract::value::{App, AppId};

use crate::ports::{Page, ReadError, Seen};
use crate::run::engine::{Cx, Effect, Run};
use crate::run::halt::Miss;

/// A page still coming is asked about again this often, and given up on this long after the first ask.
const PAGE_POLL: Duration = Duration::from_millis(100);
const PAGE_LIMIT: Duration = Duration::from_millis(3_500);
/// An app just opened may show no window for this long.
pub(crate) const LAUNCH_LIMIT: Duration = Duration::from_secs(8);

/// The app whose page the run waits for.
pub(crate) struct Paging {
    app: AppId,
    since: Instant,
    /// When to ask again; `None` while an answer is awaited.
    next: Option<Instant>,
    /// The front app is being read before asking again.
    fronting: bool,
    /// Paused since then; the pause does not count against the limit.
    paused_at: Option<Instant>,
}

impl Run {
    pub(crate) fn ask_page(&mut self, app: App, cx: &mut Cx<'_>) {
        self.page = Some(Paging {
            app: app.id.clone(),
            since: cx.now.at,
            next: None,
            fronting: false,
            paused_at: None,
        });
        cx.out.push(Effect::Prepare(app));
    }

    /// Until `window_by`, an app just opened may show no window yet: an empty read of it is read again,
    /// and its page is asked for only once a window shows, so the page's limit starts there.
    pub(crate) fn launching(&self, cx: &Cx<'_>) -> bool {
        self.rounds.window_by.is_some_and(|by| cx.now.at < by)
    }

    pub(crate) fn awaits_window(&self, seen: &Seen, cx: &Cx<'_>) -> bool {
        seen.elements.is_empty() && self.touchable_front(cx).is_some() && self.launching(cx)
    }

    /// The front app is touchable and has not been asked for its page in this run.
    pub(crate) fn unprepared_front(&self, cx: &Cx<'_>) -> Option<App> {
        self.touchable_front(cx)
            .filter(|front| !self.prepared.contains(&front.id))
    }

    /// Nothing is asked or read while paused, and the pause does not use up the wait.
    pub(crate) fn page_paused(&mut self, now: Instant) {
        if let Some(page) = self.page.as_mut() {
            page.paused_at.get_or_insert(now);
        }
    }

    pub(crate) fn page_resumed(&mut self, now: Instant) {
        if let Some(page) = self.page.as_mut()
            && let Some(paused) = page.paused_at.take()
        {
            page.since += now.saturating_duration_since(paused);
        }
    }

    /// What preparing answered: `None` while the page is still coming, otherwise how it ended. A page
    /// that never came by the limit, or an error, leaves the app unready, and its lists are parts.
    pub(crate) fn paged(
        &mut self,
        prepared: Result<Page, ReadError>,
        cx: &Cx<'_>,
    ) -> Option<Result<(), ReadError>> {
        let Some(page) = self.page.take() else {
            return Some(prepared.map(drop));
        };
        match prepared {
            Ok(Page::Coming) if cx.now.at < page.since + PAGE_LIMIT => {
                self.page = Some(Paging {
                    next: Some(cx.now.at + PAGE_POLL),
                    ..page
                });
                return None;
            }
            Ok(Page::Shown | Page::Nothing) => {}
            Ok(Page::Coming) | Err(_) => self.unready.push(page.app.clone()),
        }
        self.prepared.push(page.app);
        Some(prepared.map(drop))
    }

    pub(crate) fn page_wake(&self) -> Option<Instant> {
        self.page
            .as_ref()
            .filter(|_| self.pause.is_none())
            .and_then(|page| page.next)
    }

    /// The time to ask again has come: the front app is read first, in case the person moved.
    pub(crate) fn page_due(&mut self, cx: &mut Cx<'_>) -> bool {
        if self.pause.is_some() {
            return false;
        }
        let Some(page) = self
            .page
            .as_mut()
            .filter(|page| page.next.is_some_and(|next| cx.now.at >= next))
        else {
            return false;
        };
        page.next = None;
        page.fronting = true;
        cx.out.push(Effect::ReadFront);
        true
    }

    pub(crate) const fn page_fronting(&self) -> bool {
        matches!(&self.page, Some(Paging { fronting: true, .. }))
    }

    /// The same app is asked again; another app in front is looked at instead, and a step that was
    /// to act in the old one goes no further.
    pub(crate) fn page_front(&mut self, front: Option<App>, cx: &mut Cx<'_>) {
        let Some(page) = self.page.take() else {
            return;
        };
        match front {
            Some(app) if app.id == page.app => {
                self.page = Some(Paging {
                    fronting: false,
                    ..page
                });
                cx.out.push(Effect::Prepare(app));
            }
            moved @ (Some(_) | None) => {
                self.front = moved;
                if self.looking() {
                    self.look_again(cx);
                } else {
                    self.with_step(cx, |run, _, _, cx| {
                        run.halt(Miss::FrontMoved, cx);
                        None
                    });
                }
            }
        }
    }
}
