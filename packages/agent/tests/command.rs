use anyhow::Result;
use dove_agent::command::{Command, Parsed, parse};
use dove_contract::value::App;

const INSTALLED: [(&str, &str); 12] = [
    ("com.example.browser", "Example Web Browser"),
    ("com.example.photo", "Photo Editor"),
    ("com.example.video", "Video Editor"),
    ("com.example.jotter", "Jotter"),
    ("com.example.tasks", "Jotter and Tasks"),
    ("com.example.postbox", "Postbox"),
    ("com.example.atlas", "Atlas"),
    ("com.example.paper", "Paper Studio"),
    ("com.example.paper", "PS"),
    ("com.example.paper", "Studio"),
    ("com.example.plan", "Planner"),
    ("com.example.planner", "Planner"),
];

const MENUS: [&str; 4] = ["New Note", "New Folder…", "Show Sidebar", "Close Window"];

/// Each sentence with what it must read as, one line per command.
const TABLE: &[(&str, &[&str])] = &[
    ("open Jotter", &["open Jotter"]),
    ("Open Jotter.", &["open Jotter"]),
    ("go to Postbox", &["open Postbox"]),
    ("switch to Atlas", &["open Atlas"]),
    ("open Jotter and Tasks", &["open Jotter and Tasks"]),
    (
        "open Jotter and new note and type buy milk",
        &["open Jotter", "menu new note", "type buy milk"],
    ),
    ("open Jotter then type hi", &["open Jotter", "type hi"]),
    ("type open the door", &["type open the door"]),
    ("type buy milk and eggs.", &["type buy milk and eggs"]),
    ("type hello and press Send", &["type hello", "press send"]),
    (
        "type salt and pepper and then new note",
        &["type salt and pepper and then new note"],
    ),
    ("type copy and paste", &["type copy and paste"]),
    ("type see you then go back", &["type see you then go back"]),
    ("type hi and then open Jotter", &["type hi", "open Jotter"]),
    (
        "open Jotter then type buy milk and eggs",
        &["open Jotter", "type buy milk and eggs"],
    ),
    ("type hello and press", &["type hello and press"]),
    ("open the door", &["not found the door"]),
    ("open Atlass", &["not found Atlass"]),
    ("don't open Postbox", &["not a command"]),
    ("open PS", &["open Paper Studio"]),
    ("open studio", &["open Paper Studio"]),
    ("open Planner", &["open Planner or com.example.planner"]),
    ("new note", &["menu new note"]),
    ("New folder", &["menu new folder"]),
    (
        "show sidebar and close window",
        &["menu show sidebar", "menu close window"],
    ),
    ("new nope", &["not a command"]),
    ("press Send", &["press send"]),
    ("click the blue button", &["press the blue button"]),
    (
        "press save and close window",
        &["press save", "menu close window"],
    ),
    ("scroll down", &["scroll Down"]),
    (
        "scroll up and scroll to the bottom",
        &["scroll Up", "scroll Bottom"],
    ),
    ("scroll to the top", &["scroll Top"]),
    ("scroll sideways", &["not a command"]),
    (
        "go back then next tab and then new tab",
        &["shortcut Back", "shortcut NextTab", "shortcut NewTab"],
    ),
    (
        "go forward and previous tab",
        &["shortcut Forward", "shortcut PreviousTab"],
    ),
    (
        "search the web for rust and cats",
        &["search rust and cats"],
    ),
    (
        "search the web for rust and new tab",
        &["search rust", "shortcut NewTab"],
    ),
    ("search the web for", &["not a command"]),
    ("open Jotter and", &["not a command"]),
    ("", &["not a command"]),
    ("please open Jotter", &["open Jotter"]),
    ("can you open Jotter", &["open Jotter"]),
    ("could you please open Jotter", &["open Jotter"]),
    ("Can you please type hi", &["type hi"]),
    ("launch Postbox", &["open Postbox"]),
    (
        "please launch Postbox and new note",
        &["open Postbox", "menu new note"],
    ),
    ("please", &["not a command"]),
    ("can you", &["not a command"]),
    ("please don't open Postbox", &["not a command"]),
    ("open Jotter please", &["not found Jotter please"]),
    ("open browser", &["open Example Web Browser"]),
    ("open web browser", &["open Example Web Browser"]),
    ("switch to browser", &["open Example Web Browser"]),
    (
        "go to web browser and new note",
        &["open Example Web Browser", "menu new note"],
    ),
    ("open browser web", &["not found browser web"]),
    ("open brow", &["not found brow"]),
    ("open editor", &["open Photo Editor or com.example.video"]),
    ("open and", &["not found and"]),
];

fn installed() -> Result<Vec<App>> {
    INSTALLED
        .into_iter()
        .map(|(id, name)| {
            Ok(App {
                id: id.to_owned().try_into()?,
                name: name.to_owned().try_into()?,
            })
        })
        .collect()
}

fn line(command: &Command) -> String {
    match command {
        Command::Open { app, or } => [format!("open {}", app.name.as_str())]
            .into_iter()
            .chain(or.iter().map(|other| format!("or {}", other.id.as_str())))
            .collect::<Vec<_>>()
            .join(" "),
        Command::Menu(label) => format!("menu {}", label.as_str()),
        Command::Press(label) => format!("press {}", label.as_str()),
        Command::Type(words) => format!("type {words}"),
        Command::Scroll(way) => format!("scroll {way:?}"),
        Command::Shortcut(shortcut) => format!("shortcut {shortcut:?}"),
        Command::Return => "return".to_owned(),
        Command::SearchWeb(words) => format!("search {words}"),
    }
}

fn lines(parsed: &Parsed) -> Vec<String> {
    match parsed {
        Parsed::Commands(commands) => commands.iter().map(line).collect(),
        Parsed::NotFound(name) => vec![format!("not found {name}")],
        Parsed::NotACommand => vec!["not a command".to_owned()],
    }
}

#[test]
fn each_sentence_reads_as_its_exact_commands_or_nothing() -> Result<()> {
    let apps = installed()?;
    let menus: Vec<String> = MENUS.iter().map(|label| (*label).to_owned()).collect();
    let wrong: Vec<String> = TABLE
        .iter()
        .filter_map(|(sentence, wanted)| {
            let read = lines(&parse(sentence, &apps, &menus));
            (read != *wanted).then(|| format!("{sentence:?}: read {read:?}, wanted {wanted:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}
