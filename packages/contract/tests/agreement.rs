//! Each rule the contract states, with one value it accepts and one it refuses. `agreement.test.ts`
//! holds the same tests in the same order for the Zod schemas, so a rule read differently shows side by side.

use dove_contract::app::{AppCommand, AppEvent, HistoryQuery};
use dove_contract::run::{Instruction, RunEvent};
use dove_contract::value::{
    ApiKey, AppId, ApprovalId, ConsentText, HttpsAddress, KeyChord, KeyEnding, Point, ProviderId,
    Rect, RunId, ShortText, StepId,
};
use serde::{Serialize, de::DeserializeOwned};

const RUN: &str = "7f3c2a1e-0b4d-4e8a-9c6f-2d1e5b7a9c30";

fn reads<T: DeserializeOwned>(json: &str) -> bool {
    serde_json::from_str::<T>(json).is_ok()
}

fn written<T: Serialize + DeserializeOwned>(json: &str) -> Option<String> {
    serde_json::to_string(&serde_json::from_str::<T>(json).ok()?).ok()
}

fn quoted(text: &str) -> String {
    format!("\"{text}\"")
}

#[test]
fn an_id_is_a_lower_case_uuid() {
    assert!(reads::<RunId>(&quoted(RUN)));
    assert!(!reads::<ApprovalId>(&quoted(&RUN.to_uppercase())));
}

#[test]
fn a_provider_id_is_lower_case_words_joined_by_hyphens_up_to_32() {
    assert!(reads::<ProviderId>(r#""local-2""#));
    assert!(!reads::<ProviderId>(r#""Local""#));
    assert!(!reads::<ProviderId>(&quoted(&"a".repeat(33))));
}

#[test]
fn an_app_id_is_letters_digits_dots_and_hyphens_up_to_255() {
    assert!(reads::<AppId>(r#""com.example.Jotter""#));
    assert!(!reads::<AppId>(r#""com example""#));
    assert!(!reads::<AppId>(&quoted(&"a".repeat(256))));
}

#[test]
fn a_key_is_16_to_512_printable_characters_and_shows_only_its_last_four() {
    assert!(reads::<ApiKey>(&quoted(&"k".repeat(16))));
    assert!(!reads::<ApiKey>(&quoted(&"k".repeat(15))));
    assert!(!reads::<ApiKey>(r#""key with spaces 0123""#));
    assert!(reads::<KeyEnding>(r#""3f9a""#));
    assert!(!reads::<KeyEnding>(r#""3f9ab""#));
}

#[test]
fn text_is_trimmed_and_holds_1_to_200_characters() {
    assert_eq!(
        written::<ShortText>(r#""  Jotter  ""#).as_deref(),
        Some(r#""Jotter""#)
    );
    assert!(!reads::<ShortText>(r#""   ""#));
    assert!(!reads::<ShortText>(&quoted(&"é".repeat(201))));
    assert!(!reads::<ShortText>(r#""\ud800""#));
}

#[test]
fn a_byte_order_mark_is_trimmed_like_a_space() {
    assert_eq!(
        written::<Instruction>("\"\u{feff} Reply to Sam  \"").as_deref(),
        Some(r#""Reply to Sam""#)
    );
}

#[test]
fn an_instruction_holds_up_to_2000_characters_and_a_history_search_200() {
    assert!(reads::<Instruction>(&quoted(&"a".repeat(2000))));
    assert!(!reads::<Instruction>(&quoted(&"a".repeat(2001))));
    assert!(reads::<HistoryQuery>(&quoted(&"a".repeat(200))));
    assert!(!reads::<HistoryQuery>(&quoted(&"a".repeat(201))));
}

#[test]
fn text_to_consent_to_is_not_blank_and_up_to_4000_characters() {
    assert!(reads::<ConsentText>(r#""Kept 30 days""#));
    assert!(!reads::<ConsentText>(r#""  ""#));
    assert!(!reads::<ConsentText>(&quoted(&"a".repeat(4001))));
}

#[test]
fn an_address_is_https_with_a_host_and_up_to_2048_characters() {
    assert!(reads::<HttpsAddress>(r#""https://example.com/privacy""#));
    assert!(!reads::<HttpsAddress>(r#""http://example.com""#));
    assert!(!reads::<HttpsAddress>(r#""https:///privacy""#));
    let long = format!("https://example.com/{}", "a".repeat(2029));
    assert!(!reads::<HttpsAddress>(&quoted(&long)));
}

#[test]
fn numbers_stay_in_their_range() {
    assert!(reads::<StepId>("4294967295"));
    assert!(!reads::<StepId>("4294967296"));
    assert!(!reads::<StepId>("-1"));
    assert!(reads::<Point>(r#"{"x_pt":-2147483648,"y_pt":0}"#));
    assert!(!reads::<Point>(r#"{"x_pt":2147483648,"y_pt":0}"#));
    assert!(!reads::<Rect>(
        r#"{"x_pt":0,"y_pt":0,"width_pt":-1,"height_pt":1}"#
    ));
}

#[test]
fn a_chord_holds_command_option_or_control_and_one_key_without_shift() {
    let chord = |command: bool, key: &str| {
        format!(
            r#"{{"modifiers":{{"command":{command},"option":false,"control":false,"shift":false}},"key":"{key}"}}"#
        )
    };
    assert_eq!(
        written::<KeyChord>(&chord(true, "K")),
        Some(chord(true, "k"))
    );
    assert!(reads::<KeyChord>(&chord(true, "arrow_left")));
    assert!(!reads::<KeyChord>(&chord(false, "k")));
    assert!(!reads::<KeyChord>(&chord(true, "ab")));
    assert!(!reads::<KeyChord>(&chord(true, " ")));
}

#[test]
fn a_target_has_up_to_4_labels_around_it() {
    let step = |around: &str| {
        format!(
            r#"{{"event":"step_started","run":"{RUN}","step":1,"action":{{"kind":"move","to":{{"x_pt":10,"y_pt":20}}}},"around":[{around}]}}"#
        )
    };
    assert!(reads::<RunEvent>(&step(r#""a","b","c","d""#)));
    assert!(!reads::<RunEvent>(&step(r#""a","b","c","d","e""#)));
}

#[test]
fn a_question_has_no_choices_or_2_to_4() {
    let question = |choices: &str| {
        format!(
            r#"{{"event":"question_asked","run":"{RUN}","question":{{"id":"{RUN}","text":"Which Sam?","choices":[{choices}]}}}}"#
        )
    };
    assert!(reads::<RunEvent>(&question("")));
    assert!(reads::<RunEvent>(&question(r#""Sam Lee","Sam Ito""#)));
    assert!(!reads::<RunEvent>(&question(r#""Sam Lee""#)));
    assert!(!reads::<RunEvent>(&question(r#""a","b","c","d","e""#)));
}

#[test]
fn a_provider_offers_each_mode_once_and_at_least_one() {
    let provider = |modes: &str| {
        format!(
            r#"{{"event":"providers_listed","providers":[{{"id":"local","name":"Local","key":{{"kind":"not_needed"}},"modes":[{modes}],"retention":{{"text":"Kept 30 days","address":"https://example.com/privacy"}},"live_voice":false}}]}}"#
        )
    };
    assert!(reads::<AppEvent>(&provider(
        r#"{"mode":"fast","model":"m1"}"#
    )));
    assert!(!reads::<AppEvent>(&provider("")));
    assert!(!reads::<AppEvent>(&provider(
        r#"{"mode":"fast","model":"m1"},{"mode":"fast","model":"m2"}"#
    )));
}

#[test]
fn a_history_page_holds_10_20_or_50_runs() {
    assert!(reads::<AppCommand>(
        r#"{"command":"history","size":20,"page":0}"#
    ));
    assert!(!reads::<AppCommand>(
        r#"{"command":"history","size":30,"page":0}"#
    ));
}

#[test]
fn a_message_with_a_field_it_does_not_name_is_refused() {
    let typed = |extra: &str| {
        format!(
            r#"{{"event":"step_started","run":"{RUN}","step":3,"action":{{"kind":"type","target":{{"role":"text_field","label":"Message","bounds":{{"x_pt":0,"y_pt":0,"width_pt":64,"height_pt":28}}}},"characters":5{extra}}},"around":[]}}"#
        )
    };
    assert!(reads::<RunEvent>(&typed("")));
    assert!(!reads::<RunEvent>(&typed(r#","text":"hello""#)));
}

#[test]
fn an_ask_word_names_one_of_the_risks_a_word_can_hold() {
    let rules = |risk: &str| {
        format!(
            r#"{{"command":"update_rules","rules":{{"excluded_apps":[],"newline_apps":[],"ask_words":{{"fr":[{{"words":"supprimer","risk":"{risk}"}}]}},"acts":{{"read_and_scroll":"allow","links_tabs_menus":"allow","safe_shortcuts":"allow","send":"ask","delete":"ask","pay":"ask","install_or_terminal":"ask","other_shortcuts":"ask","unreadable_button":"ask"}}}}}}"#
        )
    };
    assert!(reads::<AppCommand>(&rules("delete")));
    assert!(!reads::<AppCommand>(&rules("explode")));
}

#[test]
fn ask_words_hold_at_least_one_language_and_each_list_at_least_one_word() {
    let rules = |words: &str| {
        format!(
            r#"{{"command":"update_rules","rules":{{"excluded_apps":[],"newline_apps":[],"ask_words":{words},"acts":{{"read_and_scroll":"allow","links_tabs_menus":"allow","safe_shortcuts":"allow","send":"ask","delete":"ask","pay":"ask","install_or_terminal":"ask","other_shortcuts":"ask","unreadable_button":"ask"}}}}}}"#
        )
    };
    assert!(reads::<AppCommand>(&rules(
        r#"{"en":[{"words":"send","risk":"send"}]}"#
    )));
    assert!(!reads::<AppCommand>(&rules("{}")));
    assert!(!reads::<AppCommand>(&rules(
        r#"{"en":[{"words":"send","risk":"send"}],"fr":[]}"#
    )));
}
