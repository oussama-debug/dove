use std::collections::HashMap;

use dove_contract::live::WindowSeen;
use dove_contract::value::{App, Rect, ShortText, WindowId};
use objc2_app_kit::NSRunningApplication;

use crate::apps::rules::is_excluded;
use crate::apps::running_app;
use crate::screen::picture::{Listed, ordinary};

/// The app a window belongs to, and whether the person keeps it away, so its titles stay unread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Owner {
    pub(crate) app: App,
    pub(crate) kept_away: bool,
}

/// The app running as `pid`, when it is one a person opens.
pub(crate) fn owner(pid: i32) -> Option<Owner> {
    let running = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?;
    let app = running_app(&running)?;
    let kept_away = is_excluded(app.id.as_str());
    Some(Owner { app, kept_away })
}

/// The window of `pid` that has the keyboard: the one at `frame`, as read through accessibility,
/// or else that app's frontmost window.
pub(crate) fn focused_window<'a>(
    listed: impl IntoIterator<Item = &'a Listed>,
    pid: i32,
    frame: Option<Rect>,
) -> Option<u32> {
    let mut first = None;
    for window in listed {
        if window.pid != pid || !ordinary(window) {
            continue;
        }
        if Some(window.frame) == frame {
            return Some(window.id);
        }
        first = first.or(Some(window.id));
    }
    first
}

/// The windows people work in, in the system's order, frontmost first, without those of `own`
/// process or of processes that are not apps. A kept-away app's window shows no title.
pub(crate) fn arrange(
    listed: Vec<(Listed, Option<String>)>,
    own: Option<i32>,
    focused: Option<u32>,
    mut owner: impl FnMut(i32) -> Option<Owner>,
) -> Vec<WindowSeen> {
    let mut owners: HashMap<i32, Option<Owner>> = HashMap::new();
    listed
        .into_iter()
        .filter(|(window, _)| ordinary(window) && Some(window.pid) != own)
        .filter_map(|(window, title)| {
            let found = owners
                .entry(window.pid)
                .or_insert_with(|| owner(window.pid))
                .as_ref()?;
            Some(WindowSeen {
                app: found.app.clone(),
                window: WindowId::new(window.id),
                title: title
                    .filter(|_| !found.kept_away)
                    .and_then(|title| ShortText::try_from(title).ok()),
                frame: window.frame,
                focused: Some(window.id) == focused,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use dove_contract::value::{App, AppId, Rect, ShortText, WindowId};

    use crate::desktop::windows::{Owner, arrange, focused_window};
    use crate::screen::picture::Listed;

    fn frame(x_pt: i32) -> Rect {
        Rect {
            x_pt,
            y_pt: 25,
            width_pt: 800,
            height_pt: 600,
        }
    }

    fn listed(id: u32, pid: i32, layer: i32, x_pt: i32) -> Listed {
        Listed {
            id,
            pid,
            layer,
            on_screen: true,
            frame: frame(x_pt),
        }
    }

    fn owner(pid: i32) -> Option<Owner> {
        let app = App {
            id: AppId::try_from(format!("example.app{pid}")).ok()?,
            name: ShortText::try_from(format!("App {pid}")).ok()?,
        };
        Some(Owner {
            app,
            kept_away: pid == 3,
        })
    }

    fn titled(windows: &[Listed]) -> Vec<(Listed, Option<String>)> {
        windows
            .iter()
            .map(|window| (*window, Some(format!("Window {}", window.id))))
            .collect()
    }

    #[test]
    fn windows_keep_the_system_order_and_leave_out_ours_menus_and_non_apps() {
        let windows = [
            listed(10, 1, 0, 0),
            listed(11, 1, 25, 0),
            listed(12, 2, 0, 0),
            listed(13, 9, 0, 0),
            listed(14, 4, 0, 0),
            listed(15, 1, 0, 40),
        ];
        let seen = arrange(titled(&windows), Some(2), Some(15), |pid| {
            (pid != 4).then(|| owner(pid)).flatten()
        });
        let ids: Vec<u32> = seen.iter().map(|window| window.window.get()).collect();
        assert_eq!(ids, [10, 13, 15]);
        let focused: Vec<bool> = seen.iter().map(|window| window.focused).collect();
        assert_eq!(focused, [false, false, true]);
        assert_eq!(
            seen.first().map(|window| window.window),
            Some(WindowId::new(10))
        );
    }

    #[test]
    fn a_kept_away_app_shows_its_window_without_a_title() {
        let seen = arrange(
            titled(&[listed(20, 3, 0, 0), listed(21, 1, 0, 0)]),
            None,
            None,
            owner,
        );
        let titles: Vec<Option<&str>> = seen
            .iter()
            .map(|window| window.title.as_ref().map(ShortText::as_str))
            .collect();
        assert_eq!(titles, [None, Some("Window 21")]);
    }

    #[test]
    fn the_focused_window_is_the_one_at_the_read_frame_or_else_the_apps_front_one() {
        let windows = [
            listed(30, 5, 0, 0),
            listed(31, 6, 25, 40),
            listed(32, 6, 0, 0),
            listed(33, 6, 0, 40),
        ];
        assert_eq!(focused_window(&windows, 6, Some(frame(40))), Some(33));
        assert_eq!(focused_window(&windows, 6, Some(frame(99))), Some(32));
        assert_eq!(focused_window(&windows, 6, None), Some(32));
        assert_eq!(focused_window(&windows, 7, None), None);
    }
}
