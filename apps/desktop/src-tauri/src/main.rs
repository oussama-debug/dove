//! The one place that names the adapters: the Mac's apps, elements, input, microphone, speech and takeover, and the
//! model providers with where each keeps its key.

use std::sync::Arc;
use std::time::{Duration, Instant};

use dove_agent::Adapters;
use dove_agent::run::Trace;
use dove_contract::value::App;
use dove_desktop::OnMain;
use dove_desktop::engine::{self, Built, Listen, Parts, Speech, Starter};
use dove_desktop::key::{self, FirstStored, KeyError, KeyPlace, Provider};
use dove_desktop::tray::Permissions;
use dove_eyes::frames::{FrameSink, Frames};
use dove_mac::{
    AppLists, End, Held, MacApps, MacCamera, MacCapture, MacElements, MacInput, MacMicrophone,
    MacSpeech, MacTakeover, SearchAddress, permission,
};
use dove_models::gemini::ear::{self as gemini_ear, GeminiEar};
use dove_models::gemini::{self, Gemini, Wire};
use dove_models::openai::{OpenAiMind, Options};
use dove_tools::registry::Tools;

/// Set to `new` to run the new engine; anything else, or nothing, keeps the old one.
const ENGINE: &str = "DOVE_ENGINE";

/// Where a search the person asks for goes; `{words}` is replaced by what they asked.
const SEARCH: &str = "https://duckduckgo.com/?q={words}";

/// The model providers, in order, and where each keeps its key: the first whose key is stored reads
/// the sentences and hears the voice.
fn providers() -> Vec<Provider> {
    vec![Provider {
        place: KeyPlace {
            service: "dev.dove.app".to_owned(),
            account: "gemini".to_owned(),
        },
        model: |place| {
            let find_key = Box::new(move || key::for_model(key::read(&place)));
            // The order of the provider's turn messages, kinds and times only, goes to the timings log.
            let trace = Box::new(|kind: Wire, since: Duration| {
                let step = match kind {
                    Wire::Start => "wire_start",
                    Wire::End => "wire_end",
                    Wire::Call => "wire_call",
                    Wire::Response => "wire_response",
                    Wire::Generated => "wire_generated",
                    Wire::Over => "wire_over",
                    Wire::Interrupted => "wire_interrupted",
                    Wire::Thoughts(tokens) => return dove_desktop::thought(tokens, since),
                    Wire::Malformed(why) => {
                        return dove_desktop::tagged("malformed", "why", why);
                    }
                };
                dove_desktop::step_took(step, since);
            });
            Box::new(Gemini::new(gemini::MODEL.to_owned(), find_key, trace))
        },
    }]
}

/// Looks for a stored key from its attributes, and writes how long that took.
fn look(place: &KeyPlace) -> Result<bool, KeyError> {
    let start = Instant::now();
    let stored = key::stored(place);
    dove_desktop::step_took("key_lookup", start.elapsed());
    stored
}

/// One timings line for each hold of the talk key, counts only.
fn held(held: Held) {
    let end = match held.end {
        End::Up => "up",
        End::Press => "press",
        End::Limit => "limit",
        End::Panic => "panic",
        End::Off => "off",
    };
    dove_desktop::held(end, held.dropped, held.took);
}

/// The engine's own timings lines, counts and kinds only.
fn trace(trace: Trace) {
    match trace {
        Trace::Page(pages) => dove_desktop::tagged("find", "page", &pages.to_string()),
        Trace::Rest(rested) => {
            dove_desktop::tagged("find", "rested", if rested { "yes" } else { "no" });
        }
    }
}

/// The new engine's planner, when the new engine is asked for and the planner's key is stored;
/// otherwise `None`, and why goes to the log.
fn planner() -> Option<(OpenAiMind, Arc<Tools>, FrameSink)> {
    if std::env::var_os(ENGINE).is_none_or(|asked| asked != "new") {
        return None;
    }
    let place = KeyPlace {
        service: "dev.dove.app".to_owned(),
        account: "openai".to_owned(),
    };
    let key = match key::read(&place) {
        Ok(Some(key)) => key,
        Ok(None) => {
            dove_desktop::log("the new engine needs the planner's key; the old one runs");
            return None;
        }
        Err(e) => {
            dove_desktop::log(&format!("the planner's key could not be read: {e}"));
            return None;
        }
    };
    let tools = Arc::new(Tools::built_in());
    let Frames { sink, newest, .. } = Frames::default();
    let mind = OpenAiMind::new(key, Options::default(), &tools, newest)
        .inspect_err(|e| dove_desktop::log(&format!("the planner cannot start: {e}")))
        .ok()?;
    Some((mind, tools, sink))
}

/// The new engine's ear, when its key is stored; without one only typed requests are taken, and
/// why goes to the log.
fn ear() -> Option<Speech> {
    let place = KeyPlace {
        service: "dev.dove.app".to_owned(),
        account: "gemini".to_owned(),
    };
    let key = match key::read(&place) {
        Ok(Some(key)) => key,
        Ok(None) => {
            dove_desktop::log("the new engine has no ear key; only typed requests are taken");
            return None;
        }
        Err(e) => {
            dove_desktop::log(&format!("the ear's key could not be read: {e}"));
            return None;
        }
    };
    let ear = GeminiEar::new(key, gemini_ear::Options::default())
        .inspect_err(|e| dove_desktop::log(&format!("the ear cannot start: {e}")))
        .ok()?;
    Some(Speech {
        ear: Box::new(ear),
        microphone: Box::new(MacCapture),
        vocabulary_limit: gemini_ear::VOCABULARY_AIM,
        settings: Listen::default(),
    })
}

fn new_engine(
    (mind, tools, sink): (OpenAiMind, Arc<Tools>, FrameSink),
    on_main: OnMain,
    search: SearchAddress,
) -> Starter {
    let (desktop, executor) = dove_mac::desktop_and_hands(on_main, Arc::new(MacApps::new(search)));
    let parts = Parts {
        desktop,
        mind,
        executor,
        tools,
        camera: MacCamera,
        sink,
        speech: ear(),
    };
    Box::new(move |tell| engine::start(parts, tell))
}

fn main() {
    let talk = dove_mac::talk(&dove_desktop::TALK)
        .inspect_err(|e| dove_desktop::log(&format!("the talk shortcut has no key: {e}")))
        .ok();
    let pressed = move || {
        if let Some(chord) = talk {
            dove_mac::hold(chord, held);
        }
    };
    dove_desktop::start(dove_mac::space_down, pressed, move |on_main| {
        let rules = dove_desktop::rules().ok()?;
        let ids = |apps: &[App]| apps.iter().map(|app| app.id.as_str().to_owned()).collect();
        dove_mac::keep_away(AppLists::new(
            ids(&rules.excluded_apps),
            ids(&rules.ask_before_typing),
        ));
        let search = SearchAddress::parse(SEARCH)?;
        let permissions = Permissions {
            read: Box::new(permission::is_on),
            ask: Box::new(permission::ask),
            open_page: Box::new(permission::open_page),
            open_speech_page: Box::new(permission::open_speech_page),
        };
        if let Some(planner) = planner() {
            let starter = new_engine(planner, on_main, search);
            return Some((Built::New(starter), permissions));
        }
        let adapters = Adapters {
            apps: Box::new(MacApps::new(search)),
            elements: Box::new(MacElements::new(
                Box::new(dove_desktop::step_took),
                Box::new(dove_desktop::log),
            )),
            input: Box::new(MacInput::new(on_main)),
            speech: Box::new(MacSpeech::new()),
            takeover: Box::new(MacTakeover::new(talk, dove_desktop::ours)),
            model: Some(Box::new(FirstStored::new(providers(), Box::new(look)))),
            microphone: Some(Box::new(MacMicrophone::default())),
            trace: Box::new(trace),
        };
        Some((Built::Old(adapters), permissions))
    });
}
