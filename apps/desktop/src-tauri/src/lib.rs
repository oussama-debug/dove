//! The shell, and the one place the app is put together: windows, shortcut, menu bar icon, and the bridge
//! that carries the pages' commands to the engine and every event back to the pages, in order.

pub mod engine;
pub mod key;
pub mod place;
pub mod spend;
pub mod tray;

mod panel;
mod shortcut;
mod timings;

pub use shortcut::{KEYS, TALK, ours};

use std::fs::OpenOptions;
use std::io::Write as _;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dove_agent::ports::{Dollars, Model};
use dove_agent::{Adapters, Agent};
use dove_contract::app::{AppCommand, AppEvent, AppFailure, Permission, Rules};
use dove_contract::run::{RunCommand, RunEvent, TranscriptStage};
use dove_runtime::ear::MicrophoneFault;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{ActivationPolicy, AppHandle, Listener as _, Manager as _, WindowEvent};

/// Runs a closure on the main thread, where macOS wants keyboard, panel and screen calls.
pub type OnMain = Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>;

/// What every page hears, in order, on the channel it gave to `messages`.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "from", rename_all = "snake_case")]
enum Message {
    Run { event: RunEvent },
    App { event: AppEvent },
}

/// Every page's channel, written by `messages` and read by `say`.
static PAGES: Mutex<Vec<Channel<Message>>> = Mutex::new(Vec::new());
/// Set once at start, and only when the Mac adapters are in the build.
static ENGINE: OnceLock<engine::Engine> = OnceLock::new();
/// The sentence being timed, from the press to the end of its run.
static SENTENCE: Mutex<timings::Timings> = Mutex::new(timings::Timings::new());

/// Starts the app. `mac` gets the main-thread runner and returns the engine it built and the permission
/// hands; `None` builds the app with no engine, and every permission shows as not checked yet.
pub fn start(
    main_key_down: fn() -> bool,
    pressed: impl Fn() + Send + Sync + 'static,
    mac: impl FnOnce(OnMain) -> Option<(engine::Built, tray::Permissions)> + Send + 'static,
) {
    let built = tauri::Builder::default()
        .plugin(tauri_nspanel::init())
        .plugin(shortcut::plugin(main_key_down, pressed))
        .manage(panel::BarState::default())
        .invoke_handler(tauri::generate_handler![messages, run, app])
        .on_window_event(|window, event| {
            if let WindowEvent::Focused(true) = event {
                let last = panel::last(window.app_handle());
                log(&format!("focus taken by {} after {last}", window.label()));
            }
        })
        .setup(move |app| {
            app.set_activation_policy(ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            panel::build(&handle)?;
            listen(&handle);
            let main = handle.clone();
            let on_main: OnMain = Arc::new(move |job| {
                if let Err(e) = main.run_on_main_thread(job) {
                    log(&format!("main thread refused a job: {e}"));
                }
            });
            let (built, permissions) = mac(on_main).unzip();
            tray::build(&handle, permissions)?;
            let engine = match built {
                Some(engine::Built::Old(adapters)) => Some(engine::Engine::Old(Agent::start(
                    metered(&handle, adapters),
                    rules()?,
                    Box::new(move |event| hear(&handle, event)),
                )?)),
                Some(engine::Built::New(starter)) => {
                    Some(engine::Engine::New(starter(Box::new(move |told| {
                        hear_new(&handle, told)
                    }))?))
                }
                None => None,
            };
            keep(engine);
            Ok(())
        })
        .build(tauri::generate_context!());
    match built {
        Ok(app) => app.run(|_, _| {}),
        Err(e) => {
            eprintln!("dove did not start: {e}");
            std::process::exit(1);
        }
    }
}

fn keep(engine: Option<engine::Engine>) {
    if let Some(engine) = engine
        && ENGINE.set(engine).is_err()
    {
        log("the engine was already started");
    }
}

/// The model's costs are summed in the app's own folder, so the total is known across restarts.
fn metered(app: &AppHandle, mut adapters: Adapters) -> Adapters {
    if let Some(model) = adapters.model.take() {
        let model = match app.path().app_data_dir() {
            Ok(dir) => {
                Box::new(spend::Metered::new(model, dir.join("model-spent"))) as Box<dyn Model>
            }
            Err(e) => {
                log(&format!("no folder for the spent sum: {e}"));
                model
            }
        };
        adapters.model = Some(model);
    }
    adapters
}

/// What the pages tell the shell: the island drawn, where each page is, and what went wrong in one.
fn listen(handle: &AppHandle) {
    let bar = handle.clone();
    handle.listen("island", move |event| panel::island(&bar, event.payload()));
    let pages = handle.clone();
    handle.listen("page", move |event| {
        panel::page_seen(&pages, event.payload())
    });
    handle.listen("blocked", |event| panel::blocked(event.payload()));
    handle.listen("broken", |event| panel::broken(event.payload()));
}

/// A page gives its channel once; from then on it hears every message.
#[tauri::command]
fn messages(channel: Channel<Message>) {
    PAGES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(channel);
}

#[tauri::command]
fn run(handle: AppHandle, command: RunCommand) -> Result<(), String> {
    if place::gives_back(&command) {
        panel::give_back_keys(handle);
    }
    match ENGINE.get() {
        Some(engine) => engine.send(command),
        None => Err("this build has no engine".to_owned()),
    }
}

/// Settings, keys and permissions are not in this build: each command gets its own failure, never made-up data.
#[tauri::command]
fn app(handle: AppHandle, command: AppCommand) -> Result<(), String> {
    let failure = match command {
        AppCommand::Rules {} => {
            let rules = rules().map_err(|e| e.to_string())?;
            say(&Message::App {
                event: AppEvent::RulesChanged { rules },
            });
            return Ok(());
        }
        AppCommand::UpdateSettings { .. } | AppCommand::UpdateRules { .. } => {
            AppFailure::SettingsNotSaved {}
        }
        AppCommand::SetKey { provider, .. } => AppFailure::KeyNotSaved { provider },
        AppCommand::History { .. } => AppFailure::HistoryNotLoaded {},
        AppCommand::ShowRun { run } => AppFailure::RunUnreadable { run },
        AppCommand::DeleteRun { run } => AppFailure::RunNotDeleted { run },
        AppCommand::DeleteAllRuns {} => AppFailure::RunsNotDeleted {},
        AppCommand::RequestPermission { permission } => {
            tray::ask(handle, permission, tray::Asked::ByPerson);
            return Ok(());
        }
        AppCommand::OpenSpeechSettings {} => {
            tray::open_speech_page(&handle);
            return Ok(());
        }
        AppCommand::Permissions {}
        | AppCommand::Providers {}
        | AppCommand::Settings {}
        | AppCommand::CheckKey { .. }
        | AppCommand::RemoveKey { .. } => return Err("not in this build".to_owned()),
    };
    say(&Message::App {
        event: AppEvent::CommandFailed { failure },
    });
    Ok(())
}

/// Each run event goes to every page; words in a transcript prove the microphone works, and a run that
/// stops for a missing permission asks for that one, the moment it is needed.
fn hear(app: &AppHandle, event: RunEvent) {
    if let RunEvent::Transcript { .. } = event {
        tray::words_heard(app);
    }
    show(app, event);
}

/// Words heard while speaking prove the microphone works; a typed request's words prove nothing. What
/// the engine cannot see or hear asks for the permission that would let it.
fn hear_new(app: &AppHandle, told: engine::Told) {
    match told {
        engine::Told::Run(event) => {
            if let RunEvent::Transcript {
                stage: TranscriptStage::Partial,
                ..
            } = *event
            {
                tray::words_heard(app);
            }
            show(app, *event);
        }
        engine::Told::Deaf(fault) => {
            log(&format!("the new engine cannot hear: {fault:?}"));
            if matches!(fault, MicrophoneFault::NotAllowed | MicrophoneFault::Silent) {
                tray::ask(app.clone(), Permission::Microphone, tray::Asked::ByRun);
            }
        }
        engine::Told::Blind(blindness) => {
            let permission = match blindness {
                engine::Blindness::Watch(_) => Permission::Accessibility,
                engine::Blindness::Read | engine::Blindness::Film(_) => Permission::ScreenRecording,
            };
            log(&format!("the new engine cannot see: {blindness:?}"));
            tray::ask(app.clone(), permission, tray::Asked::ByRun);
        }
        engine::Told::Ended => log("the new engine ended"),
    }
}

/// Shows one run event everywhere: the menu bar, the timings log, and every page.
fn show(app: &AppHandle, event: RunEvent) {
    if let Some(permission) = tray::to_ask(&event) {
        tray::ask(app.clone(), permission, tray::Asked::ByRun);
    }
    tray::doing(app, &event);
    if let Some(line) = sentence().hear(&event, Instant::now()) {
        append("timings.log", &line);
    }
    say(&Message::Run { event });
}

fn say(message: &Message) {
    let mut channels = PAGES.lock().unwrap_or_else(PoisonError::into_inner);
    // A page that reloaded or closed fails here and is dropped.
    channels.retain(|channel| channel.send(message.clone()).is_ok());
}

/// The default rules, from the settings file: the apps kept away, where typing asks first, the menus
/// never listed, and what each kind of act may do. Everything with a consequence asks first.
pub fn rules() -> Result<Rules, serde_json::Error> {
    serde_json::from_str(include_str!("../rules.json"))
}

fn sentence() -> std::sync::MutexGuard<'static, timings::Timings> {
    SENTENCE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn pressed(at_ms: u64) {
    let late = sentence().press(at_ms, Instant::now());
    if let Some(line) = late {
        append("timings.log", &line);
    }
}

/// Asked at each key down, and only when a microphone is there: the person's sound goes to the model.
fn model_hears(sound: bool) {
    sentence().voice(sound);
}

/// The record a model session opened now writes to.
fn session_record() -> timings::Record {
    sentence().session()
}

fn model_said(record: timings::Record, kind: &'static str) {
    sentence().said(record, kind);
}

fn sound_sent(record: timings::Record, ms: u64) {
    sentence().sound(record, ms);
}

fn speech_ended(record: timings::Record, hush: dove_agent::ports::Hush) {
    sentence().hushed(record, hush);
}

fn phrase_ended(record: timings::Record) {
    sentence().paused(record);
}

fn model_shown(
    record: timings::Record,
    elements: &[dove_agent::ports::Shown],
    whole: bool,
    cut: dove_agent::ports::Cut,
) {
    sentence().shown(record, elements.len(), whole);
    append("timings.log", &timings::tally(elements, whole, cut));
}

fn planned(record: timings::Record) {
    sentence().planned(record, Instant::now());
}

fn cost(record: timings::Record, cost: Dollars, estimated: bool) {
    sentence().cost(record, cost, estimated, Instant::now());
}

fn released() {
    sentence().release(Instant::now());
}

fn drawn(press_ms: Option<u64>) {
    sentence().drawn(press_ms, Instant::now());
}

/// One line for each step an adapter times, such as reading a window, with no words or names.
pub fn step_took(step: &str, took: Duration) {
    append(
        "timings.log",
        &format!("step {step} ms={}", took.as_millis()),
    );
}

/// A step told by its kind alone, such as a refused call or a settled plan: no words, no names.
pub fn tagged(step: &str, key: &str, kind: &str) {
    append("timings.log", &format!("step {step} {key}={kind}"));
}

/// How one hold of the talk key ended, and how many of its events were kept from other apps.
pub fn held(end: &str, dropped: u32, took: Duration) {
    append(
        "timings.log",
        &format!(
            "step chord_hold ms={} dropped={dropped} end={end}",
            took.as_millis()
        ),
    );
}

/// When a usage report came, and how many tokens the model had thought by then.
pub fn thought(tokens: u64, since: Duration) {
    append(
        "timings.log",
        &format!("step wire_usage ms={} thoughts={tokens}", since.as_millis()),
    );
}

/// One line in the shell's own log.
pub fn log(line: &str) {
    append("shell.log", line);
}

/// Appends to `~/Library/Logs/dove/<file>`. A log that cannot be written goes to stderr; the app goes on.
fn append(file: &str, line: &str) {
    let written = std::env::home_dir()
        .ok_or_else(|| std::io::Error::other("no home folder"))
        .and_then(|home| {
            let folder = home.join("Library/Logs/dove");
            std::fs::create_dir_all(&folder)?;
            let at = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            writeln!(
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(folder.join(file))?,
                "{at} {line}"
            )
        });
    if let Err(e) = written {
        eprintln!("{file}: {e}: {line}");
    }
}
