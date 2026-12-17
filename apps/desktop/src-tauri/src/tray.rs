//! The icon by the clock. Its tooltip says what dove is doing and how to talk to it. Its menu: each
//! permission with its state, then Quit. Choosing a permission opens its page of the system settings.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use dove_contract::app::Permission;
use dove_contract::run::{Failure, PauseReason, RunEvent, TranscriptStage};
use dove_contract::value::ApprovalId;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager as _, Wry};

use crate::KEYS;

/// Reads or asks for a permission; `None` when it cannot be read.
pub type ReadPermission = Box<dyn Fn(Permission) -> Option<bool> + Send + Sync>;

/// How the shell reads permissions and asks for them. Asking may wait for the person, so it never runs
/// on the main thread.
pub struct Permissions {
    pub read: ReadPermission,
    pub ask: ReadPermission,
    /// Opens the permission's own page of the system settings; false when it did not open.
    pub open_page: Box<dyn Fn(Permission) -> bool + Send + Sync>,
    /// Opens the page of the system settings where speech recognition is turned on.
    pub open_speech_page: Box<dyn Fn() -> bool + Send + Sync>,
}

impl std::fmt::Debug for Permissions {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Permissions")
    }
}

/// The permission to ask for after this event, the moment it was needed. The microphone is asked by
/// starting speech, which has already happened, so it is never asked here.
pub fn to_ask(event: &RunEvent) -> Option<Permission> {
    let permission = if let RunEvent::Failed {
        failure: Failure::PermissionMissing { permission },
        ..
    } = event
    {
        *permission
    } else if let RunEvent::Paused {
        reason: PauseReason::PermissionOff { permission },
        ..
    } = event
    {
        *permission
    } else {
        return None;
    };
    (permission != Permission::Microphone).then_some(permission)
}

/// Who wants a permission turned on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// A run stopped for it.
    ByRun,
    /// The person chose to turn it on.
    ByPerson,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// macOS shows its own question.
    Ask,
    /// macOS will not ask again, or cannot be asked: its page of System Settings opens.
    OpenPage,
    Nothing,
}

/// macOS asks once; after that only its page turns a permission on. A run asks at most once a launch,
/// so a failing run never opens pages by itself.
pub fn step(permission: Permission, asked: Asked, asked_before: bool) -> Step {
    let can_ask = match permission {
        Permission::SpeechRecognition | Permission::Accessibility | Permission::InputMonitoring => {
            !asked_before
        }
        Permission::Microphone | Permission::ScreenRecording => false,
    };
    match (asked, can_ask) {
        (Asked::ByRun | Asked::ByPerson, true) => Step::Ask,
        (Asked::ByPerson, false) => Step::OpenPage,
        (Asked::ByRun, false) => Step::Nothing,
    }
}

/// After asking: speech recognition waits for the person's answer, so an answer of off is final and
/// its page opens. The others answer at once, while their own question is still on screen.
pub fn page_after(permission: Permission, answer: Option<bool>) -> bool {
    permission == Permission::SpeechRecognition && answer == Some(false)
}

/// What the icon's tooltip says dove is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Doing {
    #[default]
    Ready,
    Listening,
    Working,
    Waiting,
    Asking,
    Paused,
}

impl Doing {
    /// What dove is doing once this event is heard.
    pub const fn after(event: &RunEvent) -> Self {
        match event {
            RunEvent::Listening { .. }
            | RunEvent::Transcript {
                stage: TranscriptStage::Partial,
                ..
            } => Self::Listening,
            RunEvent::Started { .. }
            | RunEvent::GettingReady { .. }
            | RunEvent::Transcript {
                stage: TranscriptStage::Final,
                ..
            }
            | RunEvent::StepStarted { .. }
            | RunEvent::StepFinished { .. }
            | RunEvent::StepRetried { .. }
            | RunEvent::ApprovalSettled { .. }
            | RunEvent::CourseChanged { .. }
            | RunEvent::Annotation { .. }
            | RunEvent::Resumed { .. } => Self::Working,
            RunEvent::WaitingForModel { .. } => Self::Waiting,
            RunEvent::ResultUnknown { .. }
            | RunEvent::ApprovalNeeded { .. }
            | RunEvent::ApprovalTimed { .. }
            | RunEvent::QuestionAsked { .. } => Self::Asking,
            RunEvent::Paused { .. } => Self::Paused,
            RunEvent::Finished { .. } | RunEvent::Stopped { .. } | RunEvent::Failed { .. } => {
                Self::Ready
            }
        }
    }

    /// The state in a word or two, then the shortcut as the island shows it.
    pub fn tooltip(self) -> String {
        match self {
            Self::Ready => format!("Ready. Hold {KEYS} to talk"),
            Self::Listening => "Listening. Let go to start".to_owned(),
            Self::Working => format!("Working. Hold {KEYS} to talk"),
            Self::Waiting => format!("Waiting for an answer. Hold {KEYS} to talk"),
            Self::Asking => format!("Needs you. Press {KEYS} to answer"),
            Self::Paused => format!("Paused. Hold {KEYS} to talk"),
        }
    }
}

/// The run as the tooltip sees it: the approvals and the question still open, and what it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    approvals: Vec<ApprovalId>,
    question: bool,
    shown: Doing,
}

impl Status {
    /// What the tooltip shows after this event, only when it changed. An open ask outlasts the
    /// working and waiting events that come while it waits.
    pub fn hear(&mut self, event: &RunEvent) -> Option<Doing> {
        match event {
            RunEvent::ApprovalNeeded { approval, .. } => {
                if !self.approvals.contains(&approval.id) {
                    self.approvals.push(approval.id);
                }
            }
            RunEvent::ApprovalSettled { approval, .. } => {
                self.approvals.retain(|id| id != approval)
            }
            RunEvent::QuestionAsked { .. } => self.question = true,
            RunEvent::WaitingForModel { .. } | RunEvent::StepStarted { .. } => {
                self.question = false
            }
            RunEvent::Started { .. }
            | RunEvent::Finished { .. }
            | RunEvent::Stopped { .. }
            | RunEvent::Failed { .. } => {
                self.approvals.clear();
                self.question = false;
            }
            RunEvent::Listening { .. }
            | RunEvent::GettingReady { .. }
            | RunEvent::Transcript { .. }
            | RunEvent::StepFinished { .. }
            | RunEvent::StepRetried { .. }
            | RunEvent::ResultUnknown { .. }
            | RunEvent::CourseChanged { .. }
            | RunEvent::Annotation { .. }
            | RunEvent::Paused { .. }
            | RunEvent::Resumed { .. }
            | RunEvent::ApprovalTimed { .. } => {}
        }
        let open = !self.approvals.is_empty() || self.question;
        let doing = Doing::after(event);
        let now = if open && (doing == Doing::Working || doing == Doing::Waiting) {
            Doing::Asking
        } else {
            doing
        };
        (now != self.shown).then(|| {
            self.shown = now;
            now
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    On,
    Off,
    NotCheckedYet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub permission: Permission,
    pub seen: Seen,
}

const SHOWN: [Permission; 4] = [
    Permission::Microphone,
    Permission::SpeechRecognition,
    Permission::Accessibility,
    Permission::InputMonitoring,
];

/// macOS gives no safe way to read the microphone permission, so it is on only once speech returned words in this launch.
pub fn rows(read: &dyn Fn(Permission) -> Option<bool>, words_heard: bool) -> [Row; 4] {
    SHOWN.map(|permission| {
        let known = match permission {
            Permission::Microphone => words_heard.then_some(true),
            Permission::SpeechRecognition
            | Permission::Accessibility
            | Permission::InputMonitoring
            | Permission::ScreenRecording => read(permission),
        };
        Row {
            permission,
            seen: match known {
                Some(true) => Seen::On,
                Some(false) => Seen::Off,
                None => Seen::NotCheckedYet,
            },
        }
    })
}

impl Row {
    pub fn text(self) -> String {
        let seen = match self.seen {
            Seen::On => "On",
            Seen::Off => "Off",
            Seen::NotCheckedYet => "Not checked yet",
        };
        format!("{}: {seen}", name(self.permission))
    }
}

const fn name(permission: Permission) -> &'static str {
    match permission {
        Permission::Microphone => "Microphone",
        Permission::SpeechRecognition => "Speech Recognition",
        Permission::Accessibility => "Accessibility",
        Permission::InputMonitoring => "Input Monitoring",
        Permission::ScreenRecording => "Screen Recording",
    }
}

struct Tray {
    items: Vec<MenuItem<Wry>>,
    permissions: Permissions,
    words_heard: AtomicBool,
    /// Asked for in this launch.
    asked: Mutex<Vec<Permission>>,
    status: Mutex<Status>,
}

pub(crate) fn build(app: &AppHandle, permissions: Option<Permissions>) -> tauri::Result<()> {
    let permissions = permissions.unwrap_or_else(|| Permissions {
        read: Box::new(|_| None),
        ask: Box::new(|_| None),
        open_page: Box::new(|_| false),
        open_speech_page: Box::new(|| false),
    });
    let read = &permissions.read;
    let items = rows(&read, false)
        .iter()
        .map(|row| MenuItem::with_id(app, name(row.permission), row.text(), true, None::<&str>))
        .collect::<tauri::Result<Vec<_>>>()?;
    let quit = MenuItem::with_id(app, "quit", "Quit dove", true, None::<&str>)?;
    let gap = PredefinedMenuItem::separator(app)?;
    let mut entries: Vec<&dyn tauri::menu::IsMenuItem<Wry>> = Vec::new();
    entries.extend(
        items
            .iter()
            .map(|item| item as &dyn tauri::menu::IsMenuItem<Wry>),
    );
    entries.push(&gap);
    entries.push(&quit);
    TrayIconBuilder::with_id("dove")
        .icon_templated(Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .tooltip(Doing::Ready.tooltip())
        .menu(&Menu::with_items(app, &entries)?)
        .show_menu_on_left_click(true)
        .on_tray_icon_event(|icon, event| {
            if let TrayIconEvent::Enter { .. } = event {
                refresh(icon.app_handle());
            }
        })
        .on_menu_event(|app, event| chosen(app, event.id().as_ref()))
        .build(app)?;
    app.manage(Tray {
        items,
        permissions,
        words_heard: AtomicBool::new(false),
        asked: Mutex::new(Vec::new()),
        status: Mutex::new(Status::default()),
    });
    Ok(())
}

/// Speech returned words, so the microphone works.
pub(crate) fn words_heard(app: &AppHandle) {
    if let Some(tray) = app.try_state::<Tray>() {
        tray.words_heard.store(true, Ordering::Relaxed);
    }
}

/// The tooltip follows what the run is doing. It is set on the main thread without waiting, since
/// events come on the engine's thread.
pub(crate) fn doing(app: &AppHandle, event: &RunEvent) {
    let Some(tray) = app.try_state::<Tray>() else {
        return;
    };
    let changed = tray
        .status
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .hear(event);
    let Some(now) = changed else {
        return;
    };
    let shown = app.clone();
    let set = app.run_on_main_thread(move || {
        if let Some(icon) = shown.tray_by_id("dove")
            && let Err(e) = icon.set_tooltip(Some(now.tooltip()))
        {
            crate::log(&format!("tooltip not updated: {e}"));
        }
    });
    if let Err(e) = set {
        crate::log(&format!("tooltip not updated: {e}"));
    }
}

pub(crate) fn refresh(app: &AppHandle) {
    let Some(tray) = app.try_state::<Tray>() else {
        return;
    };
    let now = rows(
        &tray.permissions.read,
        tray.words_heard.load(Ordering::Relaxed),
    );
    for (item, row) in tray.items.iter().zip(now) {
        if let Err(e) = item.set_text(row.text()) {
            crate::log(&format!("menu not updated: {e}"));
        }
    }
}

fn chosen(app: &AppHandle, id: &str) {
    if id == "quit" {
        app.exit(0);
        return;
    }
    let Some(&permission) = SHOWN.iter().find(|p| name(**p) == id) else {
        return;
    };
    if let Some(tray) = app.try_state::<Tray>() {
        open_page(&tray, permission);
    }
}

/// Opens the settings page where speech recognition is turned on.
pub(crate) fn open_speech_page(app: &AppHandle) {
    if let Some(tray) = app.try_state::<Tray>()
        && !(tray.permissions.open_speech_page)()
    {
        crate::log("the speech settings page did not open");
    }
}

fn open_page(tray: &Tray, permission: Permission) {
    if !(tray.permissions.open_page)(permission) {
        crate::log("a permission page did not open");
    }
}

/// Asks for one permission off the main thread, or opens its page, then shows its state in the menu.
pub(crate) fn ask(app: AppHandle, permission: Permission, asked: Asked) {
    let Some(tray) = app.try_state::<Tray>() else {
        return;
    };
    let before = {
        let mut list = tray.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let before = list.contains(&permission);
        if !before {
            list.push(permission);
        }
        before
    };
    match step(permission, asked, before) {
        Step::Nothing => {}
        Step::OpenPage => open_page(&tray, permission),
        Step::Ask => {
            let spawned = std::thread::Builder::new()
                .name("dove-ask".to_owned())
                .spawn(move || {
                    let Some(tray) = app.try_state::<Tray>() else {
                        return;
                    };
                    if page_after(permission, (tray.permissions.ask)(permission)) {
                        open_page(&tray, permission);
                    }
                    let shown = app.clone();
                    if let Err(e) = app.run_on_main_thread(move || refresh(&shown)) {
                        crate::log(&format!("menu not updated: {e}"));
                    }
                });
            if let Err(e) = spawned {
                crate::log(&format!("permission not asked: {e}"));
            }
        }
    }
}
