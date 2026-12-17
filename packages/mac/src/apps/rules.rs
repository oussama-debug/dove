use std::path::{Path, PathBuf};

/// The apps the person's settings keep away, and those where typing asks first. An entry matches every
/// id that starts with it, so one entry covers an app's helpers and its other editions.
#[derive(Debug, Default)]
pub struct AppLists {
    kept_away: Vec<String>,
    ask_typing: Vec<String>,
}

impl AppLists {
    pub const fn new(kept_away: Vec<String>, ask_typing: Vec<String>) -> Self {
        Self {
            kept_away,
            ask_typing,
        }
    }

    pub fn keeps_away(&self, id: &str) -> bool {
        starts(&self.kept_away, id)
    }

    pub fn asks_typing(&self, id: &str) -> bool {
        starts(&self.ask_typing, id)
    }
}

fn starts(list: &[String], id: &str) -> bool {
    list.iter().any(|entry| id.starts_with(entry.as_str()))
}

/// Never read and never acted in: an app on the person's list, or one that fills passwords for the system.
/// Before the lists are given, every app.
pub(crate) fn is_excluded(bundle: &str) -> bool {
    super::lists().is_none_or(|lists| lists.keeps_away(bundle))
        || super::declared_of(bundle).fills_passwords
}

/// Typing here asks first: an app on the person's list, or one that runs the programs it opens. Before
/// the lists are given, every app.
pub(crate) fn is_terminal(bundle: &str) -> bool {
    super::lists().is_none_or(|lists| lists.asks_typing(bundle))
        || super::declared_of(bundle).runs_commands
}

/// What an app says about itself in its bundle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Declared {
    pub(crate) runs_commands: bool,
    pub(crate) fills_passwords: bool,
}

/// Programs and scripts: an app that opens them in the `Shell` role runs commands.
const COMMANDS: [&str; 2] = ["public.unix-executable", "public.shell-script"];

/// The system's extension point for apps that fill passwords and passkeys.
const CREDENTIAL_PROVIDER: &str = "com.apple.authentication-services-credential-provider-ui";

/// From an app's Info.plist and the extension points of the extensions it carries.
pub(crate) fn declared(info: &plist::Value, extension_points: &[String]) -> Declared {
    let opens_commands = |kind: &plist::Dictionary| {
        kind.get("CFBundleTypeRole")
            .and_then(plist::Value::as_string)
            == Some("Shell")
            && kind
                .get("LSItemContentTypes")
                .and_then(plist::Value::as_array)
                .is_some_and(|types| {
                    types
                        .iter()
                        .filter_map(plist::Value::as_string)
                        .any(|kind| COMMANDS.contains(&kind))
                })
    };
    let runs_commands = info
        .as_dictionary()
        .and_then(|info| info.get("CFBundleDocumentTypes"))
        .and_then(plist::Value::as_array)
        .is_some_and(|kinds| {
            kinds
                .iter()
                .filter_map(plist::Value::as_dictionary)
                .any(opens_commands)
        });
    Declared {
        runs_commands,
        fills_passwords: extension_points
            .iter()
            .any(|point| point == CREDENTIAL_PROVIDER),
    }
}

/// The extension point an app extension's Info.plist names, in the older or the newer form.
pub(crate) fn extension_point(info: &plist::Value) -> Option<String> {
    let info = info.as_dictionary()?;
    [
        ("NSExtension", "NSExtensionPointIdentifier"),
        ("EXAppExtensionAttributes", "EXExtensionPointIdentifier"),
    ]
    .into_iter()
    .find_map(|(outer, inner)| {
        info.get(outer)?
            .as_dictionary()?
            .get(inner)?
            .as_string()
            .map(str::to_owned)
    })
}

/// Every name a person may say for one app, the one macOS shows first, each once.
pub(crate) fn names(
    shown: &str,
    file: &str,
    display: Option<&str>,
    bundle: Option<&str>,
) -> Vec<String> {
    let mut names: Vec<String> = Vec::with_capacity(4);
    let shown = shown.strip_suffix(".app").unwrap_or(shown);
    let file = file.strip_suffix(".app").unwrap_or(file);
    for name in [Some(shown), display, Some(file), bundle]
        .into_iter()
        .flatten()
    {
        let name = name.trim();
        if !name.is_empty()
            && !names
                .iter()
                .any(|known| known.to_lowercase() == name.to_lowercase())
        {
            names.push(name.to_owned());
        }
    }
    names
}

/// Folders are walked into, and a link only when it names an app bundle: a linked plain folder could loop.
pub(crate) fn worth_walking(is_folder: bool, is_link: bool, named_app: bool) -> bool {
    (is_folder && !is_link) || (is_link && named_app)
}

/// A bundle inside another app, such as a helper, is not an app a person opens.
pub(crate) fn inside_another_app(path: &Path) -> bool {
    path.parent().is_some_and(|parent| {
        parent
            .components()
            .any(|part| part.as_os_str().to_string_lossy().ends_with(".app"))
    })
}

/// Every app bundle a live lookup found, each once, in the order given: folders first, then running
/// apps, then the system index, which may be off or stale and answers one path a line.
pub(crate) fn live_places(
    folders: Vec<PathBuf>,
    running: Vec<PathBuf>,
    indexed: &str,
) -> Vec<PathBuf> {
    let indexed = indexed
        .lines()
        .filter(|line| !line.is_empty())
        .map(PathBuf::from);
    let mut places: Vec<PathBuf> = Vec::new();
    for place in folders.into_iter().chain(running).chain(indexed) {
        if !inside_another_app(&place) && !places.contains(&place) {
            places.push(place);
        }
    }
    places
}

/// A yes-or-no key in an app's Info.plist, such as `LSBackgroundOnly`, given as a number or as text.
pub(crate) fn flag_on(number: Option<bool>, text: Option<&str>) -> bool {
    number.unwrap_or(false) || text.is_some_and(|text| matches!(text, "1" | "YES" | "yes" | "true"))
}

/// Where a web search goes: an https address with one `{words}` where the words go. Set by the app, never here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchAddress {
    before: String,
    after: String,
}

impl SearchAddress {
    pub fn parse(template: &str) -> Option<Self> {
        let rest = template.strip_prefix("https://")?;
        let host_end = rest.find(['/', '?'])?;
        let (before, after) = template.split_once("{words}")?;
        let good = !rest[..host_end].contains("{words}")
            && !after.contains("{words}")
            && !template.contains(char::is_whitespace);
        good.then(|| Self {
            before: before.to_owned(),
            after: after.to_owned(),
        })
    }

    pub(crate) fn with(&self, words: &str) -> String {
        let mut address = self.before.clone();
        for byte in words.trim().bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    address.push(char::from(byte));
                }
                b' ' => address.push('+'),
                other => {
                    const HEX: &[u8; 16] = b"0123456789ABCDEF";
                    address.push('%');
                    address.push(char::from(HEX[usize::from(other >> 4)]));
                    address.push(char::from(HEX[usize::from(other & 0x0f)]));
                }
            }
        }
        address.push_str(&self.after);
        address
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use crate::apps::rules::{
        AppLists, Declared, SearchAddress, declared, extension_point, flag_on, inside_another_app,
        live_places, names, worth_walking,
    };

    #[test]
    fn a_link_is_followed_only_to_an_app_bundle() {
        assert!(worth_walking(true, false, false));
        assert!(worth_walking(true, false, true));
        assert!(worth_walking(false, true, true));
        assert!(!worth_walking(false, true, false));
        assert!(!worth_walking(false, false, true));
    }

    fn invented_lists() -> AppLists {
        AppLists::new(
            vec!["org.example.vault".to_owned()],
            vec!["org.example.shell".to_owned()],
        )
    }

    #[test]
    fn a_listed_app_its_helpers_and_its_editions_are_kept_away() {
        let lists = invented_lists();
        for id in [
            "org.example.vault",
            "org.example.vault.Helper",
            "org.example.vault7",
        ] {
            assert!(lists.keeps_away(id), "{id}");
            assert!(!lists.asks_typing(id), "{id}");
        }
        assert!(!lists.keeps_away("org.example.notes"));
        assert!(!lists.keeps_away("org.example"));
    }

    #[test]
    fn typing_asks_first_in_a_listed_app_and_its_helpers() {
        let lists = invented_lists();
        assert!(lists.asks_typing("org.example.shell"));
        assert!(lists.asks_typing("org.example.shell.Helper"));
        assert!(!lists.asks_typing("org.example.notes"));
    }

    fn dictionary(pairs: Vec<(&str, plist::Value)>) -> plist::Value {
        plist::Value::Dictionary(
            pairs
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        )
    }

    fn document_type(role: &str, kinds: &[&str]) -> plist::Value {
        dictionary(vec![
            ("CFBundleTypeRole", role.into()),
            (
                "LSItemContentTypes",
                plist::Value::Array(kinds.iter().map(|kind| (*kind).into()).collect()),
            ),
        ])
    }

    fn info(kinds: Vec<plist::Value>) -> plist::Value {
        dictionary(vec![("CFBundleDocumentTypes", plist::Value::Array(kinds))])
    }

    #[test]
    fn an_app_that_opens_programs_in_the_shell_role_runs_commands() {
        let opens = info(vec![
            document_type("Editor", &["public.plain-text"]),
            document_type("Shell", &["public.unix-executable"]),
        ]);
        assert!(declared(&opens, &[]).runs_commands);
        let script = info(vec![document_type("Shell", &["public.shell-script"])]);
        assert!(declared(&script, &[]).runs_commands);
    }

    #[test]
    fn a_shell_role_for_its_own_files_or_programs_only_viewed_is_not_running_commands() {
        let own = info(vec![document_type("Shell", &["org.example.token"])]);
        assert!(!declared(&own, &[]).runs_commands);
        let viewed = info(vec![document_type("Viewer", &["public.unix-executable"])]);
        assert!(!declared(&viewed, &[]).runs_commands);
        assert_eq!(declared(&info(Vec::new()), &[]), Declared::default());
        assert_eq!(
            declared(&plist::Value::Boolean(true), &[]),
            Declared::default()
        );
    }

    #[test]
    fn an_app_with_a_credential_provider_extension_fills_passwords() {
        let points = [
            "org.example.share".to_owned(),
            "com.apple.authentication-services-credential-provider-ui".to_owned(),
        ];
        assert!(declared(&info(Vec::new()), &points).fills_passwords);
        assert!(!declared(&info(Vec::new()), &points[..1]).fills_passwords);
    }

    #[test]
    fn an_extension_point_is_read_in_either_form() {
        let older = dictionary(vec![(
            "NSExtension",
            dictionary(vec![(
                "NSExtensionPointIdentifier",
                "org.example.point".into(),
            )]),
        )]);
        let newer = dictionary(vec![(
            "EXAppExtensionAttributes",
            dictionary(vec![(
                "EXExtensionPointIdentifier",
                "org.example.point".into(),
            )]),
        )]);
        assert_eq!(
            extension_point(&older).as_deref(),
            Some("org.example.point")
        );
        assert_eq!(
            extension_point(&newer).as_deref(),
            Some("org.example.point")
        );
        assert_eq!(extension_point(&dictionary(Vec::new())), None);
    }

    #[test]
    fn an_app_known_only_to_the_live_lookup_is_found() {
        let folders = vec![PathBuf::from("/Applications/Jotter.app")];
        let indexed = "/Applications/Jotter.app\n/Users/me/Tools/Editor.app\n";
        assert_eq!(
            live_places(folders, Vec::new(), indexed),
            vec![
                PathBuf::from("/Applications/Jotter.app"),
                PathBuf::from("/Users/me/Tools/Editor.app")
            ]
        );
    }

    #[test]
    fn an_app_inside_another_app_is_left_out() {
        assert!(inside_another_app(Path::new(
            "/Applications/Big.app/Contents/Helpers/Helper.app"
        )));
        assert!(!inside_another_app(Path::new("/Applications/Big.app")));
        assert!(!inside_another_app(Path::new("/Users/me/my.apps/Tool.app")));
        let indexed = "/Applications/Big.app/Contents/Helpers/Helper.app\n";
        assert_eq!(
            live_places(Vec::new(), Vec::new(), indexed),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn with_the_index_giving_nothing_a_running_app_is_still_found() {
        let running = vec![PathBuf::from("/Volumes/Disk/Viewer.app")];
        assert_eq!(
            live_places(Vec::new(), running, ""),
            vec![PathBuf::from("/Volumes/Disk/Viewer.app")]
        );
    }

    #[test]
    fn a_flag_is_known_from_either_form() {
        assert!(flag_on(Some(true), None));
        assert!(flag_on(None, Some("1")));
        assert!(!flag_on(Some(false), Some("0")));
        assert!(!flag_on(None, None));
    }

    #[test]
    fn names_come_once_with_the_shown_name_first() {
        assert_eq!(
            names(
                "Rechner",
                "Reckoner.app",
                Some("Reckoner"),
                Some("Reckoner")
            ),
            ["Rechner", "Reckoner"]
        );
        assert_eq!(
            names("Jotter.app", "Jotter.app", None, Some("jotter")),
            ["Jotter"]
        );
        assert_eq!(
            names(" ", "Quill Studio Pro.app", None, Some("Quill")),
            ["Quill Studio Pro", "Quill"]
        );
    }

    #[test]
    fn a_search_carries_exactly_the_words() {
        let search = SearchAddress::parse("https://search.example/find?q={words}&safe=1");
        let Some(search) = search else {
            panic!("a good address was refused");
        };
        assert_eq!(
            search.with("rust traits"),
            "https://search.example/find?q=rust+traits&safe=1"
        );
        assert_eq!(
            search.with("a&b=c #1 café"),
            "https://search.example/find?q=a%26b%3Dc+%231+caf%C3%A9&safe=1"
        );
    }

    #[test]
    fn a_search_address_is_https_with_one_place_for_the_words() {
        assert_eq!(
            SearchAddress::parse("http://search.example/?q={words}"),
            None
        );
        assert_eq!(SearchAddress::parse("https://search.example/?q="), None);
        assert_eq!(
            SearchAddress::parse("https://search.example/?q={words}&r={words}"),
            None
        );
        assert_eq!(SearchAddress::parse("https://{words}.example/"), None);
        assert_eq!(
            SearchAddress::parse("https://search.example/?q={words} x"),
            None
        );
    }
}
