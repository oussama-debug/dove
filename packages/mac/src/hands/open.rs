use std::time::Instant;

use dove_agent::ports::{AppError, Apps};
use dove_contract::live::{NotSent, Outcome, Refusal};
use dove_contract::value::{App, ShortText};
use objc2_app_kit::{NSApplicationActivationPolicy, NSWorkspace};

use crate::apps::rules::is_excluded;
use crate::apps::{MacApps, running_app};

/// Brings forward the app called `name`, running or installed, opening it when it is not running.
/// A name no app has now is looked for again across the whole computer before it counts as gone.
pub(crate) fn open(apps: &MacApps, name: &ShortText, by: Instant) -> Result<(), Outcome> {
    let wanted = name.as_str();
    let found = matching(wanted, running().into_iter().chain(apps.installed()))
        .or_else(|| matching(wanted, apps.look_again(by)))
        .ok_or(Outcome::NotSent(NotSent::Gone))?;
    if is_excluded(found.id.as_str()) {
        return Err(Outcome::Refused(Refusal::NeverTouched));
    }
    apps.open(&found).map_err(|error| match error {
        AppError::Gone => Outcome::NotSent(NotSent::Gone),
        AppError::Refused => Outcome::Refused(Refusal::NeverTouched),
    })
}

/// The apps running now that a person opens, in the system's order.
fn running() -> Vec<App> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .filter_map(|app| running_app(&app))
        .collect()
}

/// The first app whose name is `wanted`, ignoring case and the spaces around it.
pub(crate) fn matching(wanted: &str, apps: impl IntoIterator<Item = App>) -> Option<App> {
    let wanted = wanted.trim().to_lowercase();
    apps.into_iter()
        .find(|app| app.name.as_str().trim().to_lowercase() == wanted)
}

#[cfg(test)]
mod tests {
    use dove_contract::value::{App, AppId, ShortText};

    use crate::hands::open::matching;

    fn app(id: &str, name: &str) -> Option<App> {
        Some(App {
            id: AppId::try_from(id.to_owned()).ok()?,
            name: ShortText::try_from(name.to_owned()).ok()?,
        })
    }

    fn apps() -> Vec<App> {
        [
            app("example.first", "Editor Plus"),
            app("example.second", "Editor"),
            app("example.third", "Ñandú"),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    #[test]
    fn an_app_is_found_by_its_whole_name_in_any_case() {
        let found = |name: &str| matching(name, apps()).map(|app| app.id);
        assert_eq!(
            found("editor"),
            app("example.second", "Editor").map(|app| app.id)
        );
        assert_eq!(
            found("  EDITOR plus "),
            app("example.first", "Editor Plus").map(|app| app.id)
        );
        assert_eq!(
            found("ñandú"),
            app("example.third", "Ñandú").map(|app| app.id)
        );
    }

    #[test]
    fn a_part_of_a_name_is_not_a_match() {
        assert_eq!(matching("edit", apps()), None);
        assert_eq!(matching("plus", apps()), None);
        assert_eq!(matching("", apps()), None);
    }
}
