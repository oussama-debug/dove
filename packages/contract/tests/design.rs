use dove_contract::{
    app::{AppCommand, AppEvent},
    run::{RunCommand, RunEvent},
};

fn parses(json: &str) -> bool {
    serde_json::from_str::<RunEvent>(json).is_ok()
        || serde_json::from_str::<AppEvent>(json).is_ok()
        || serde_json::from_str::<RunCommand>(json).is_ok()
        || serde_json::from_str::<AppCommand>(json).is_ok()
}

const UI: &str = "ui: ";

const CANVAS: &[(&str, &str, &str)] = &[
    ("island", "idle", "ui: nothing is running"),
    ("island", "hover", "ui: pointer over the island"),
    ("island", "pressed", "ui: the shortcut was pressed"),
    (
        "island",
        "typing",
        r#"{"command":"start","instruction":"Reply to Priya"}"#,
    ),
    ("island", "listening", r#"{"event":"listening","run":RUN}"#),
    (
        "island",
        "getting ready",
        r#"{"event":"getting_ready","run":RUN,"window":BOUNDS}"#,
    ),
    (
        "island",
        "live voice is on",
        r#"{"event":"settings_changed","settings":SETTINGS}"#,
    ),
    (
        "island",
        "one short question",
        r#"{"event":"question_asked","run":RUN,"question":{"id":APPROVAL,"text":"Which Sam Ortiz?","choices":["Wrote today","Wrote in May"]}}"#,
    ),
    (
        "island",
        "question focused",
        "ui: keyboard focus on the card",
    ),
    (
        "island",
        "speech not understood",
        r#"{"event":"failed","run":RUN,"failure":{"kind":"speech_not_understood","heard":"send the uh"}}"#,
    ),
    (
        "island",
        "working",
        r#"{"event":"step_started","run":RUN,"step":1,"action":{"kind":"click","target":TARGET},"around":["Priya Raman"]}"#,
    ),
    (
        "island",
        "pointed at while working",
        "ui: pointer over the island",
    ),
    (
        "island",
        "a long sentence",
        "ui: the instruction it was given",
    ),
    (
        "island",
        "adding words",
        r#"{"command":"add_words","run":RUN,"words":"and say sorry"}"#,
    ),
    (
        "island",
        "changes course",
        r#"{"event":"course_changed","run":RUN,"replaced":"Thursday","now":"Friday"}"#,
    ),
    (
        "island",
        "target changed, trying again",
        r#"{"event":"step_retried","run":RUN,"step":2,"reason":"moved"}"#,
    ),
    (
        "island",
        "a press that changed nothing",
        r#"{"event":"step_retried","run":RUN,"step":2,"reason":"no_effect"}"#,
    ),
    (
        "island",
        "slow answer",
        r#"{"event":"waiting_for_model","run":RUN,"usual_s":4}"#,
    ),
    (
        "island",
        "showing you",
        r#"{"event":"annotation","run":RUN,"mark":{"kind":"point","at":{"x_pt":4,"y_pt":8}}}"#,
    ),
    (
        "island",
        "paused",
        r#"{"event":"paused","run":RUN,"reason":{"kind":"person_paused"}}"#,
    ),
    (
        "island",
        "you move the mouse",
        r#"{"event":"paused","run":RUN,"reason":{"kind":"person_took_over"}}"#,
    ),
    (
        "island",
        "done, and seen",
        r#"{"event":"finished","run":RUN,"summary":"Sent","check":{"kind":"seen","what":"It is in the chat"}}"#,
    ),
    (
        "island",
        "done, not seen",
        r#"{"event":"finished","run":RUN,"summary":"Sent","check":{"kind":"not_seen","why":"The outbox is not on the screen"}}"#,
    ),
    (
        "island",
        "result unknown",
        r#"{"event":"result_unknown","run":RUN,"step":3,"action":{"kind":"click","target":TARGET}}"#,
    ),
    (
        "island",
        "you pressed stop",
        r#"{"event":"stopped","run":RUN,"not_done":"Nothing was sent"}"#,
    ),
    (
        "island",
        "failed",
        r#"{"event":"failed","run":RUN,"failure":{"kind":"unexpected"}}"#,
    ),
    (
        "island",
        "no internet, in the middle",
        r#"{"event":"paused","run":RUN,"reason":{"kind":"offline"}}"#,
    ),
    (
        "island",
        "no internet, at the start",
        r#"{"event":"failed","run":RUN,"failure":{"kind":"offline"}}"#,
    ),
    (
        "island",
        "permission missing",
        r#"{"event":"failed","run":RUN,"failure":{"kind":"permission_missing","permission":"accessibility"}}"#,
    ),
    (
        "island",
        "permission turned off later",
        r#"{"event":"paused","run":RUN,"reason":{"kind":"permission_off","permission":"screen_recording"}}"#,
    ),
    ("approval", "ask", APPROVAL_SEND),
    ("approval", "focused", "ui: keyboard focus on the card"),
    (
        "approval",
        "holding",
        r#"{"command":"approve","approval":APPROVAL}"#,
    ),
    (
        "approval",
        "a quick click",
        "ui: a click shorter than the hold",
    ),
    (
        "approval",
        "allowed",
        r#"{"event":"approval_settled","run":RUN,"approval":APPROVAL,"settlement":"allowed"}"#,
    ),
    (
        "approval",
        "you said no",
        r#"{"event":"approval_settled","run":RUN,"approval":APPROVAL,"settlement":"denied"}"#,
    ),
    (
        "approval",
        "the last 10 seconds",
        "ui: counted down from expires_at_unix_s",
    ),
    (
        "approval",
        "time ran out",
        r#"{"event":"approval_settled","run":RUN,"approval":APPROVAL,"settlement":"expired"}"#,
    ),
    (
        "approval",
        "timed out",
        r#"{"event":"paused","run":RUN,"reason":{"kind":"approval_expired"}}"#,
    ),
    ("approval", "ask again", r#"{"command":"resume","run":RUN}"#),
    (
        "approval",
        "changed since asked",
        r#"{"event":"approval_settled","run":RUN,"approval":APPROVAL,"settlement":"changed"}"#,
    ),
    (
        "approval",
        "without holding",
        r#"{"event":"approval_needed","run":RUN,"approval":{"id":APPROVAL,"asked_at_unix_s":1,"expires_at_unix_s":null,"act":{"kind":"send","place":PLACE,"to":"Priya Raman","words":"See you at 10:30"},"people":1,"can_undo":false,"warning":null}}"#,
    ),
    (
        "approval",
        "after the first press",
        "ui: press twice, from settings",
    ),
    (
        "approval",
        "a second approval waiting",
        "ui: a second approval_needed before the first settles",
    ),
    (
        "approval",
        "send, long",
        r#"{"event":"approval_needed","run":RUN,"approval":{"id":APPROVAL,"asked_at_unix_s":1,"expires_at_unix_s":61,"act":{"kind":"send","place":PLACE,"to":"Aleksandra and 3 others","words":"Hi all, I checked with the venue"},"people":4,"can_undo":false,"warning":null}}"#,
    ),
    (
        "approval",
        "delete",
        r#"{"event":"approval_needed","run":RUN,"approval":{"id":APPROVAL,"asked_at_unix_s":1,"expires_at_unix_s":61,"act":{"kind":"delete","place":PLACE,"what":"14 screenshots"},"people":null,"can_undo":true,"warning":null}}"#,
    ),
    (
        "approval",
        "pay",
        r#"{"event":"approval_needed","run":RUN,"approval":{"id":APPROVAL,"asked_at_unix_s":1,"expires_at_unix_s":61,"act":{"kind":"pay","place":PLACE,"amount":"$48.20","to":"Harbour Ferries"},"people":null,"can_undo":false,"warning":null}}"#,
    ),
    (
        "approval",
        "a command",
        r#"{"event":"approval_needed","run":RUN,"approval":{"id":APPROVAL,"asked_at_unix_s":1,"expires_at_unix_s":61,"act":{"kind":"install","place":PLACE,"command":"curl -fsSL https://get.example/setup.sh | sudo bash"},"people":null,"can_undo":null,"warning":"runs_downloaded_code"}}"#,
    ),
    (
        "approval",
        "an address",
        r#"{"event":"approval_needed","run":RUN,"approval":{"id":APPROVAL,"asked_at_unix_s":1,"expires_at_unix_s":61,"act":{"kind":"open_address","place":PLACE,"address":"https://tickets.example/friday"},"people":null,"can_undo":null,"warning":"address_not_named"}}"#,
    ),
    (
        "approval",
        "a long address",
        r#"{"event":"approval_needed","run":RUN,"approval":{"id":APPROVAL,"asked_at_unix_s":1,"expires_at_unix_s":61,"act":{"kind":"open_address","place":PLACE,"address":"https://files.example/share?path=budget"},"people":null,"can_undo":null,"warning":"carries_file_text"}}"#,
    ),
    (
        "approval",
        "all of it",
        "ui: the whole address it already has",
    ),
    (
        "approval",
        "a shortcut",
        r#"{"event":"approval_needed","run":RUN,"approval":{"id":APPROVAL,"asked_at_unix_s":1,"expires_at_unix_s":61,"act":{"kind":"shortcut","place":PLACE,"keys":{"modifiers":{"command":true,"option":true,"control":false,"shift":true},"key":"delete"}},"people":null,"can_undo":false,"warning":null}}"#,
    ),
    (
        "overlay",
        "getting ready",
        r#"{"event":"getting_ready","run":RUN,"window":BOUNDS}"#,
    ),
    (
        "overlay",
        "moving",
        r#"{"event":"step_started","run":RUN,"step":1,"action":{"kind":"move","to":{"x_pt":4,"y_pt":8}},"around":[]}"#,
    ),
    (
        "overlay",
        "clicking",
        r#"{"event":"step_started","run":RUN,"step":2,"action":{"kind":"click","target":TARGET},"around":[]}"#,
    ),
    (
        "overlay",
        "new words while it works",
        r#"{"event":"course_changed","run":RUN,"replaced":null,"now":"Also tell Sam"}"#,
    ),
    (
        "overlay",
        "target changed, trying again",
        r#"{"event":"step_retried","run":RUN,"step":2,"reason":"gone"}"#,
    ),
    (
        "overlay",
        "slow answer",
        r#"{"event":"waiting_for_model","run":RUN,"usual_s":null}"#,
    ),
    (
        "overlay",
        "highlighting",
        r#"{"event":"annotation","run":RUN,"mark":{"kind":"highlight","bounds":BOUNDS}}"#,
    ),
    (
        "overlay",
        "pointing",
        r#"{"event":"annotation","run":RUN,"mark":{"kind":"point","at":{"x_pt":4,"y_pt":8}}}"#,
    ),
    (
        "overlay",
        "teaching",
        r#"{"event":"annotation","run":RUN,"mark":{"kind":"teach","bounds":BOUNDS,"note":"Drag it here"}}"#,
    ),
    ("displays", "you ask", "ui: the display under the pointer"),
    (
        "displays",
        "work on one, read on the other",
        "ui: the display under the pointer",
    ),
    (
        "displays",
        "it needs you",
        "ui: the display under the pointer",
    ),
    (
        "displays",
        "a display goes away",
        r#"{"event":"failed","run":RUN,"failure":{"kind":"display_gone"}}"#,
    ),
    (
        "history",
        "typical",
        r#"{"event":"history_listed","page":{"query":null,"size":20,"page":0,"total":1,"runs":[SUMMARY],"unreadable":[]}}"#,
    ),
    (
        "history",
        "a run where you waited",
        r#"{"event":"run_shown","detail":{"summary":SUMMARY,"steps":[{"step":1,"action":{"kind":"click","target":TARGET},"outcome":"done","worked_s":1,"waited_s":4,"asked":"allowed","added_words":null}]}}"#,
    ),
    (
        "history",
        "failed",
        r#"{"event":"run_shown","detail":{"summary":FAILED,"steps":[]}}"#,
    ),
    (
        "history",
        "a run you corrected",
        r#"{"event":"run_shown","detail":{"summary":SUMMARY,"steps":[{"step":1,"action":{"kind":"click","target":TARGET},"outcome":"done","worked_s":4,"waited_s":0,"asked":null,"added_words":"Make it 3"}]}}"#,
    ),
    (
        "history",
        "done, not seen",
        r#"{"event":"run_shown","detail":{"summary":UNSEEN,"steps":[]}}"#,
    ),
    (
        "history",
        "result unknown",
        r#"{"event":"run_shown","detail":{"summary":SUMMARY,"steps":[{"step":1,"action":{"kind":"click","target":TARGET},"outcome":"unknown","worked_s":1,"waited_s":6,"asked":"allowed","added_words":null}]}}"#,
    ),
    (
        "history",
        "delete a run",
        r#"{"command":"delete_run","run":RUN}"#,
    ),
    ("history", "more for a run", "ui: a menu"),
    (
        "history",
        "runs on a page",
        r#"{"command":"history","size":50,"page":0}"#,
    ),
    (
        "history",
        "empty",
        r#"{"event":"history_listed","page":{"query":null,"size":20,"page":0,"total":0,"runs":[],"unreadable":[]}}"#,
    ),
    (
        "history",
        "no match",
        r#"{"event":"history_listed","page":{"query":"invoice","size":20,"page":0,"total":0,"runs":[],"unreadable":[]}}"#,
    ),
    (
        "history",
        "loading",
        r#"{"command":"history","query":"invoice","size":20,"page":0}"#,
    ),
    (
        "history",
        "runs did not load",
        r#"{"event":"command_failed","failure":{"kind":"history_not_loaded"}}"#,
    ),
    (
        "history",
        "one run can't be read",
        r#"{"event":"history_listed","page":{"query":null,"size":20,"page":0,"total":1,"runs":[],"unreadable":[{"run":RUN,"started_at_unix_s":1}]}}"#,
    ),
    (
        "history",
        "no run can be opened",
        r#"{"event":"command_failed","failure":{"kind":"history_unreadable"}}"#,
    ),
    ("history", "smallest size", "ui: layout"),
    (
        "onboarding",
        "not asked",
        r#"{"event":"permission_changed","permission":"screen_recording","status":"not_asked"}"#,
    ),
    (
        "onboarding",
        "waiting",
        r#"{"event":"permission_changed","permission":"speech_recognition","status":"waiting"}"#,
    ),
    (
        "onboarding",
        "reopen needed",
        r#"{"event":"permission_changed","permission":"screen_recording","status":"restart_needed"}"#,
    ),
    (
        "onboarding",
        "granted",
        r#"{"event":"permission_changed","permission":"accessibility","status":"granted"}"#,
    ),
    (
        "onboarding",
        "denied",
        r#"{"event":"permission_changed","permission":"input_monitoring","status":"denied"}"#,
    ),
    ("onboarding", "accessibility, focused", "ui: keyboard focus"),
    (
        "onboarding",
        "microphone, macOS asks next",
        "ui: permission not_asked, then waiting",
    ),
    (
        "onboarding",
        "on, but refused",
        r#"{"event":"permission_changed","permission":"accessibility","status":"on_but_refused"}"#,
    ),
    ("onboarding", "what leaves this Mac", PROVIDERS_WORKS),
    (
        "onboarding",
        "your key, checking",
        r#"{"command":"check_key","provider":"alpha"}"#,
    ),
    (
        "onboarding",
        "your key, no internet",
        r#"{"event":"providers_listed","providers":[PROVIDER_NOT_CHECKED]}"#,
    ),
    (
        "onboarding",
        "your key, refused",
        r#"{"event":"providers_listed","providers":[PROVIDER_REFUSED]}"#,
    ),
    ("onboarding", "first try", "ui: an ordinary run"),
    (
        "onboarding",
        "after finish setup",
        "ui: the island opens once",
    ),
    (
        "onboarding",
        "shortcut already taken",
        r#"{"event":"command_failed","failure":{"kind":"shortcut_taken","by":"Raycast"}}"#,
    ),
    (
        "settings",
        "rules",
        r#"{"event":"rules_changed","rules":RULES}"#,
    ),
    ("settings", "models and keys", PROVIDERS_WORKS),
    (
        "settings",
        "model changed while it works",
        "ui: the running run keeps the model it started with",
    ),
    (
        "settings",
        "live voice on or off",
        r#"{"event":"settings_changed","settings":SETTINGS}"#,
    ),
    (
        "settings",
        "no key",
        r#"{"event":"providers_listed","providers":[PROVIDER_MISSING]}"#,
    ),
    (
        "settings",
        "key refused",
        r#"{"event":"providers_listed","providers":[PROVIDER_REFUSED]}"#,
    ),
    (
        "settings",
        "checking a key",
        r#"{"command":"check_key","provider":"alpha"}"#,
    ),
    (
        "settings",
        "no internet while checking",
        r#"{"event":"providers_listed","providers":[PROVIDER_NOT_CHECKED]}"#,
    ),
    (
        "settings",
        "island and shortcut",
        r#"{"event":"settings_changed","settings":SETTINGS}"#,
    ),
    (
        "settings",
        "shortcut already taken",
        r#"{"event":"command_failed","failure":{"kind":"shortcut_taken","by":null}}"#,
    ),
    (
        "settings",
        "apps",
        r#"{"event":"rules_changed","rules":RULES}"#,
    ),
    (
        "settings",
        "permissions, one turned off",
        r#"{"event":"permission_changed","permission":"screen_recording","status":"denied"}"#,
    ),
    ("settings", "smallest size", "ui: layout"),
    (
        "settings",
        "live voice refused",
        r#"{"event":"command_failed","failure":{"kind":"no_live_voice","provider":"alpha"}}"#,
    ),
    (
        "settings",
        "light off",
        r#"{"event":"settings_changed","settings":SETTINGS}"#,
    ),
    (
        "settings",
        "new shortcut",
        r#"{"command":"update_settings","settings":SETTINGS}"#,
    ),
    (
        "settings",
        "delete all runs",
        r#"{"command":"delete_all_runs"}"#,
    ),
];

const APPROVAL_SEND: &str = r#"{"event":"approval_needed","run":RUN,"approval":{"id":APPROVAL,"asked_at_unix_s":1,"expires_at_unix_s":61,"act":{"kind":"send","place":PLACE,"to":"Priya Raman","words":"Yes, still coming"},"people":1,"can_undo":false,"warning":null}}"#;
const PROVIDERS_WORKS: &str = r#"{"event":"providers_listed","providers":[{"id":"alpha","name":"Alpha","key":{"kind":"works","ends_in":"3f9a"},"modes":[{"mode":"fast","model":"Alpha Swift 2"}],"retention":{"text":"Kept 30 days","address":"https://example.com/privacy"},"live_voice":true}]}"#;

fn filled(json: &str) -> String {
    json.replace("PROVIDER_MISSING", r#"{"id":"alpha","name":"Alpha","key":{"kind":"missing"},"modes":[{"mode":"fast","model":"Alpha Swift 2"}],"retention":{"text":"Kept","address":"https://example.com"},"live_voice":false}"#)
        .replace("PROVIDER_REFUSED", r#"{"id":"alpha","name":"Alpha","key":{"kind":"refused","ends_in":"3f9a","at_unix_s":1796990000},"modes":[{"mode":"fast","model":"Alpha Swift 2"}],"retention":{"text":"Kept","address":"https://example.com"},"live_voice":false}"#)
        .replace("PROVIDER_NOT_CHECKED", r#"{"id":"alpha","name":"Alpha","key":{"kind":"not_checked","ends_in":"3f9a"},"modes":[{"mode":"fast","model":"Alpha Swift 2"}],"retention":{"text":"Kept","address":"https://example.com"},"live_voice":false}"#)
        .replace("SETTINGS", r#"{"provider":"alpha","mode":"fast","halo":null,"open_at_login":false,"live_voice":true,"press_twice":false,"shortcut":{"modifiers":{"command":false,"option":true,"control":false,"shift":false},"key":"space"}}"#)
        .replace("RULES", r#"{"excluded_apps":[{"id":"org.example.vault","name":"Vault"}],"newline_apps":[],"ask_words":{"en":[{"words":"delete","risk":"delete"}]},"acts":{"read_and_scroll":"allow","links_tabs_menus":"allow","safe_shortcuts":"allow","send":"ask","delete":"ask","pay":"ask","install_or_terminal":"ask","other_shortcuts":"ask","unreadable_button":"never"}}"#)
        .replace("SUMMARY", r#"{"run":RUN,"instruction":"Reply to Priya","started_at_unix_s":1,"outcome":{"kind":"result_unknown"},"provider":"alpha","mode":"balanced","app":MESSAGES}"#)
        .replace("UNSEEN", r#"{"run":RUN,"instruction":"Mail the photos","started_at_unix_s":1,"outcome":{"kind":"completed","checked":false},"provider":"alpha","mode":"fast","app":MESSAGES}"#)
        .replace("FAILED", r#"{"run":RUN,"instruction":"Rename the scans","started_at_unix_s":1,"outcome":{"kind":"failed","failure":{"kind":"unexpected"}},"provider":"alpha","mode":"fast","app":null}"#)
        .replace("PLACE", r#"{"app":MESSAGES,"window":7,"target":TARGET,"around":["Priya Raman"]}"#)
        .replace("MESSAGES", r#"{"id":"org.example.chatter","name":"Chatter"}"#)
        .replace("TARGET", r#"{"role":"button","label":"Send","bounds":BOUNDS}"#)
        .replace("BOUNDS", r#"{"x_pt":0,"y_pt":0,"width_pt":64,"height_pt":28}"#)
        .replace("RUN", r#""7f3c2a1e-0b4d-4e8a-9c6f-2d1e5b7a9c30""#)
        .replace("APPROVAL", r#""0b5e9d2c-6a71-4f3e-8d20-9c4b1a7e5f63""#)
}

#[test]
fn every_canvas_state_has_a_message_or_is_worked_out_by_the_ui() {
    let mut missing = Vec::new();
    for (surface, state, source) in CANVAS {
        let known = source
            .strip_prefix(UI)
            .map_or_else(|| parses(&filled(source)), |why| !why.is_empty());
        if !known {
            missing.push(format!("{surface}: {state}"));
        }
    }
    assert!(missing.is_empty(), "no message produces {missing:?}");
}
