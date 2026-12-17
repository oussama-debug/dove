pub(crate) mod rules;

use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError, RwLock};
use std::time::{Duration, Instant};

use dove_agent::ports::{AppError, Apps};
use dove_contract::value::{App, AppId, ShortText};
use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_foundation::{NSBundle, NSFileManager, NSNumber, NSString, NSURL};

use crate::apps::rules::{AppLists, Declared, SearchAddress, is_excluded};

/// The apps the person's settings keep away and where typing asks first; set once at start.
static LISTS: OnceLock<AppLists> = OnceLock::new();

/// What each app declares about itself, read once from its bundle.
static DECLARED: LazyLock<Mutex<HashMap<String, Declared>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Gives the adapters the person's lists, before any of them acts. Until then every app is kept away.
/// Returns `false` when lists were already given; the first stay.
pub fn keep_away(lists: AppLists) -> bool {
    LISTS.set(lists).is_ok()
}

/// The person's lists, or none before they are given.
pub(crate) fn lists() -> Option<&'static AppLists> {
    LISTS.get()
}

/// What the app with this id declares, read from its bundle once.
pub(crate) fn declared_of(bundle: &str) -> Declared {
    if let Some(known) = DECLARED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(bundle)
    {
        return *known;
    }
    let Some(place) = NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle))
        .and_then(|address| address.path())
    else {
        return Declared::default();
    };
    let read = read_declared(Path::new(&place.to_string()));
    DECLARED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(bundle.to_owned(), read);
    read
}

/// An unreadable Info.plist declares nothing; the person's lists still hold.
fn read_declared(place: &Path) -> Declared {
    let info = plist::Value::from_file(place.join("Contents/Info.plist"))
        .unwrap_or(plist::Value::Boolean(false));
    let mut points = Vec::new();
    for folder in ["Contents/PlugIns", "Contents/Extensions"] {
        let Ok(entries) = std::fs::read_dir(place.join(folder)) else {
            continue;
        };
        for entry in entries.flatten() {
            if let Ok(extension) = plist::Value::from_file(entry.path().join("Contents/Info.plist"))
                && let Some(point) = rules::extension_point(&extension)
            {
                points.push(point);
            }
        }
    }
    rules::declared(&info, &points)
}

/// Installed apps are read again this often, in the background.
const REFRESH: Duration = Duration::from_secs(60);

/// An app and the bundle it was found in, so a copy found only by a live lookup opens from its own place.
#[derive(Clone, Debug)]
struct Found {
    app: App,
    place: PathBuf,
}

/// Opens apps through `NSWorkspace`. Installed apps are read once, refreshed in the background, and looked
/// for live on a miss, so the folders read are never the limit of what can be opened.
#[derive(Debug)]
pub struct MacApps {
    search: SearchAddress,
    installed: Arc<RwLock<Vec<Found>>>,
    _refresh: Sender<()>,
}

impl MacApps {
    /// Reads the installed apps once before it returns, then keeps them fresh on its own thread.
    pub fn new(search: SearchAddress) -> Self {
        let installed = Arc::new(RwLock::new(found_at(folder_places())));
        let (refresh, stop) = mpsc::channel::<()>();
        let shared = Arc::clone(&installed);
        std::thread::spawn(move || {
            while let Err(RecvTimeoutError::Timeout) = stop.recv_timeout(REFRESH) {
                let fresh = found_at(folder_places());
                keep(&shared, fresh);
            }
        });
        Self {
            search,
            installed,
            _refresh: refresh,
        }
    }

    fn place_of(&self, app: &App) -> Option<PathBuf> {
        self.installed
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|found| found.app == *app)
            .map(|found| found.place.clone())
    }
}

/// The fresh list, plus what an earlier live lookup found that is still on disk.
fn keep(cache: &RwLock<Vec<Found>>, fresh: Vec<Found>) {
    let mut cache = cache.write().unwrap_or_else(PoisonError::into_inner);
    let earlier = std::mem::replace(&mut *cache, fresh);
    for found in earlier {
        if found.place.exists() && !cache.iter().any(|known| known.app == found.app) {
            cache.push(found);
        }
    }
}

impl Apps for MacApps {
    fn installed(&self) -> Vec<App> {
        self.installed
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|found| found.app.clone())
            .collect()
    }

    fn look_again(&self, by: Instant) -> Vec<App> {
        let places = rules::live_places(folder_places(), running_places(), &indexed(by));
        let fresh = found_at(places);
        let apps = fresh.iter().map(|found| found.app.clone()).collect();
        keep(&self.installed, fresh);
        apps
    }

    fn front(&self) -> Option<App> {
        let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        running_app(&front)
    }

    fn untouchable(&self, app: &App) -> bool {
        is_excluded(app.id.as_str())
    }

    fn open(&self, app: &App) -> Result<(), AppError> {
        if is_excluded(app.id.as_str()) {
            return Err(AppError::Refused);
        }
        let workspace = NSWorkspace::sharedWorkspace();
        let place = match self.place_of(app) {
            Some(place) => NSURL::fileURLWithPath(&NSString::from_str(&place.to_string_lossy())),
            None => workspace
                .URLForApplicationWithBundleIdentifier(&NSString::from_str(app.id.as_str()))
                .ok_or(AppError::Gone)?,
        };
        let how = NSWorkspaceOpenConfiguration::configuration();
        how.setActivates(true);
        workspace.openApplicationAtURL_configuration_completionHandler(&place, &how, None);
        Ok(())
    }

    fn search_web(&self, words: &str) -> Result<App, AppError> {
        let address = NSURL::URLWithString(&NSString::from_str(&self.search.with(words)))
            .ok_or(AppError::Refused)?;
        let workspace = NSWorkspace::sharedWorkspace();
        let browser = workspace
            .URLForApplicationToOpenURL(&address)
            .ok_or(AppError::Gone)?;
        let browser = NSBundle::bundleWithURL(&browser)
            .and_then(|bundle| bundle_app(&bundle))
            .ok_or(AppError::Gone)?;
        if workspace.openURL(&address) {
            Ok(browser)
        } else {
            Err(AppError::Refused)
        }
    }
}

/// Every app bundle the system index knows, wherever it is, or nothing when the index is off or slow.
/// The query is fixed: nothing the person said goes into it.
fn indexed(by: Instant) -> String {
    let Ok(mut child) = Command::new("/usr/bin/mdfind")
        .arg("kMDItemContentType == 'com.apple.application-bundle'")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return String::new();
    };
    let Some(mut out) = child.stdout.take() else {
        return String::new();
    };
    let (done, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        drop(out.read_to_string(&mut text).map(|_| done.send(text)));
    });
    let left = by.saturating_duration_since(Instant::now());
    let text = answer.recv_timeout(left).unwrap_or_default();
    // The index answered or ran out of time; either way the process is done with.
    drop(child.kill());
    drop(child.wait());
    text
}

/// The bundles of the apps running now, which may live anywhere.
fn running_places() -> Vec<PathBuf> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter_map(|running| running.bundleURL()?.path())
        .map(|path| PathBuf::from(path.to_string()))
        .collect()
}

/// The front app or any running app, by the name macOS shows for it.
pub(crate) fn running_app(running: &NSRunningApplication) -> Option<App> {
    let id = AppId::try_from(running.bundleIdentifier()?.to_string()).ok()?;
    let name = ShortText::try_from(running.localizedName()?.to_string()).ok()?;
    Some(App { id, name })
}

/// The process of a running app, if it runs.
pub(crate) fn pid_of(app: &App) -> Option<i32> {
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(
        &NSString::from_str(app.id.as_str()),
    );
    running
        .iter()
        .map(|one| one.processIdentifier())
        .find(|pid| *pid > 0)
}

/// Where the bundle of a running process is.
pub(crate) fn path_of(pid: i32) -> Option<PathBuf> {
    let path = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?
        .bundleURL()?
        .path()?;
    Some(PathBuf::from(path.to_string()))
}

/// The bundle id of a running process.
pub(crate) fn bundle_of(pid: i32) -> Option<String> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?
        .bundleIdentifier()
        .map(|id| id.to_string())
}

fn bundle_app(bundle: &NSBundle) -> Option<App> {
    let id = AppId::try_from(bundle.bundleIdentifier()?.to_string()).ok()?;
    let path = bundle.bundlePath().to_string();
    let shown = NSFileManager::defaultManager()
        .displayNameAtPath(&NSString::from_str(&path))
        .to_string();
    let name = ShortText::try_from(shown.strip_suffix(".app").unwrap_or(&shown).to_owned()).ok()?;
    Some(App { id, name })
}

const FOLDERS: [&str; 4] = [
    "/Applications",
    "/System/Applications",
    "/System/Applications/Utilities",
    "/System/Library/CoreServices/Applications",
];

/// The system's own services: only those of its apps that show in the Dock are apps a person opens.
const SERVICES: &str = "/System/Library/CoreServices";

fn folder_places() -> Vec<PathBuf> {
    let mut bundles = Vec::new();
    let home = std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications"));
    for folder in FOLDERS.iter().map(PathBuf::from).chain(home) {
        collect(&folder, 2, &mut bundles);
    }
    let mut services = Vec::new();
    collect(Path::new(SERVICES), 1, &mut services);
    bundles.extend(services.into_iter().filter(|place| !in_dock_never(place)));
    bundles
}

/// `LSUIElement`: the app runs with no Dock icon, as a helper of the system.
fn in_dock_never(place: &Path) -> bool {
    NSBundle::bundleWithPath(&NSString::from_str(&place.to_string_lossy()))
        .is_none_or(|bundle| flag(&bundle, "LSUIElement"))
}

/// A yes-or-no key of a bundle's Info.plist.
fn flag(bundle: &NSBundle, key: &str) -> bool {
    let value = bundle.objectForInfoDictionaryKey(&NSString::from_str(key));
    let number = value
        .as_ref()
        .and_then(|value| value.downcast_ref::<NSNumber>().map(NSNumber::boolValue));
    let written = value
        .as_ref()
        .and_then(|value| value.downcast_ref::<NSString>().map(NSString::to_string));
    rules::flag_on(number, written.as_deref())
}

fn found_at(places: Vec<PathBuf>) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::with_capacity(places.len() * 2);
    for place in places {
        for app in apps_at(&place) {
            if !found.iter().any(|known| known.app == app) {
                found.push(Found {
                    app,
                    place: place.clone(),
                });
            }
        }
    }
    found
}

fn collect(path: &Path, depth: u8, into: &mut Vec<PathBuf>) {
    if path.extension().is_some_and(|extension| extension == "app") {
        into.push(path.to_owned());
        return;
    }
    let Some(inner) = depth.checked_sub(1) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let named_app = path.extension().is_some_and(|extension| extension == "app");
        if entry
            .file_type()
            .is_ok_and(|kind| rules::worth_walking(kind.is_dir(), kind.is_symlink(), named_app))
        {
            collect(&path, inner, into);
        }
    }
}

/// One `App` for each name of the bundle at `path`, the name macOS shows first.
fn apps_at(path: &Path) -> Vec<App> {
    let text = NSString::from_str(&path.to_string_lossy());
    let Some(bundle) = NSBundle::bundleWithPath(&text) else {
        return Vec::new();
    };
    if flag(&bundle, "LSBackgroundOnly") {
        return Vec::new();
    }
    let Some(id) = bundle
        .bundleIdentifier()
        .and_then(|id| AppId::try_from(id.to_string()).ok())
    else {
        return Vec::new();
    };
    let info = |key: &str| {
        bundle
            .objectForInfoDictionaryKey(&NSString::from_str(key))
            .and_then(|value| value.downcast::<NSString>().ok())
            .map(|value| value.to_string())
    };
    let shown = NSFileManager::defaultManager()
        .displayNameAtPath(&text)
        .to_string();
    let file = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (display, name) = (info("CFBundleDisplayName"), info("CFBundleName"));
    rules::names(&shown, &file, display.as_deref(), name.as_deref())
        .into_iter()
        .filter_map(|name| ShortText::try_from(name).ok())
        .map(|name| App {
            id: id.clone(),
            name,
        })
        .collect()
}
