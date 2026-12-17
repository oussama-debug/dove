//! The one place that names the adapters: the Mac's desktop, hands, camera and microphone, and the
//! model providers with where each keeps its key.

pub mod keys;
mod log;

pub use dove_mac::OnMain;
pub use log::log;

use std::sync::Arc;

use dove_contract::app::Rules;
use dove_contract::value::App;
use dove_eyes::frames::Frames;
use dove_mac::{AppLists, MacApps, MacCamera, MacCapture, SearchAddress, permission};
use dove_models::gemini::ear::{self as gemini_ear, GeminiEar};
use dove_models::openai::{OpenAiMind, Options};
use dove_tools::registry::Tools;

use crate::compose::keys::KeyPlace;
use crate::engine::{self, Engine, Listen, Off, Parts, Seam, Speech, Told};
use crate::permission::{self as asking, Asked, Asker, Permissions};

/// Where a search the person asks for goes; `{words}` is replaced by what they asked.
const SEARCH: &str = "https://duckduckgo.com/?q={words}";

const PLANNER: KeyPlace = KeyPlace {
    service: "dev.dove.app",
    account: "openai",
};

const EAR: KeyPlace = KeyPlace {
    service: "dev.dove.app",
    account: "gemini",
};

/// What the shell holds: the island's seam, and the hands that ask for permissions.
#[derive(Debug)]
pub struct Started {
    pub seam: Seam,
    pub asker: Arc<Asker>,
}

/// Builds the engine and starts it. Without the planner's key it does not start, and the seam says
/// a key is needed; why goes to the log.
pub fn start(on_main: OnMain) -> Started {
    let asker = Arc::new(Asker::new(Permissions {
        ask: Box::new(permission::ask),
        open_page: Box::new(permission::open_page),
    }));
    let (mut teller, shown) = engine::seam();
    let asks = Arc::clone(&asker);
    let tell = move |told: Told| {
        match &told {
            Told::Deaf(fault) => log(&format!("the engine cannot hear: {fault:?}")),
            Told::Blind(blindness) => log(&format!("the engine cannot see: {blindness:?}")),
            Told::Ended => log("the engine ended"),
            Told::Run(_) => {}
        }
        if let Some(permission) = asking::needed(&told) {
            asks.ask(permission, Asked::ByRun);
        }
        teller.tell(told);
    };
    let engine = match built(on_main) {
        Ok(parts) => match engine::start(parts, tell) {
            Ok(bridge) => Engine::Running(bridge),
            Err(e) => {
                log(&format!("the engine did not start: {e}"));
                Engine::Off(Off::CannotStart)
            }
        },
        Err(off) => Engine::Off(off),
    };
    Started {
        seam: Seam { engine, shown },
        asker,
    }
}

type Built = Parts<dove_mac::MacDesktop, OpenAiMind, dove_mac::MacHands, MacCamera>;

fn built(on_main: OnMain) -> Result<Built, Off> {
    let rules = rules().map_err(|e| {
        log(&format!("the default rules could not be read: {e}"));
        Off::CannotStart
    })?;
    let ids = |apps: &[App]| apps.iter().map(|app| app.id.as_str().to_owned()).collect();
    dove_mac::keep_away(AppLists::new(
        ids(&rules.excluded_apps),
        ids(&rules.ask_before_typing),
    ));
    let search = SearchAddress::parse(SEARCH).ok_or_else(|| {
        log("the search address is not valid");
        Off::CannotStart
    })?;
    let key = match keys::read(PLANNER) {
        Ok(Some(key)) => key,
        Ok(None) => {
            log("the engine needs the planner's key; nothing is acted on until it is stored");
            return Err(Off::NeedsKey);
        }
        Err(e) => {
            log(&format!("the planner's key could not be read: {e}"));
            return Err(Off::CannotStart);
        }
    };
    let tools = Arc::new(Tools::built_in());
    let Frames { sink, newest, .. } = Frames::default();
    let mind = OpenAiMind::new(key, Options::default(), &tools, newest).map_err(|e| {
        log(&format!("the planner cannot start: {e}"));
        Off::CannotStart
    })?;
    let (desktop, executor) = dove_mac::desktop_and_hands(on_main, Arc::new(MacApps::new(search)));
    Ok(Parts {
        desktop,
        mind,
        executor,
        tools,
        camera: MacCamera,
        sink,
        speech: ear(),
    })
}

/// The ear, when its key is stored; without one only typed requests are taken, and why goes to
/// the log.
fn ear() -> Option<Speech> {
    let key = match keys::read(EAR) {
        Ok(Some(key)) => key,
        Ok(None) => {
            log("the engine has no ear key; only typed requests are taken");
            return None;
        }
        Err(e) => {
            log(&format!("the ear's key could not be read: {e}"));
            return None;
        }
    };
    let ear = GeminiEar::new(key, gemini_ear::Options::default())
        .inspect_err(|e| log(&format!("the ear cannot start: {e}")))
        .ok()?;
    Some(Speech {
        ear: Box::new(ear),
        microphone: Box::new(MacCapture),
        vocabulary_limit: gemini_ear::VOCABULARY_AIM,
        settings: Listen::default(),
    })
}

/// The default rules, from the settings file: the apps kept away, where typing asks first, the menus
/// never listed, and what each kind of act may do. Everything with a consequence asks first.
///
/// # Errors
/// When the settings file does not match the contract.
pub fn rules() -> Result<Rules, serde_json::Error> {
    serde_json::from_str(include_str!("../../rules.json"))
}
