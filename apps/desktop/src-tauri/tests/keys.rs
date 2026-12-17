use dove_contract::run::RunCommand;
use dove_contract::value::ApprovalId;
use dove_desktop::place::{Keys, gives_back, keys};

#[test]
fn the_field_opening_takes_the_keyboard() {
    assert_eq!(keys(false, true, false, false), Keys::Take);
}

#[test]
fn the_field_closing_gives_the_keyboard_back_at_once() {
    assert_eq!(keys(true, false, true, false), Keys::GiveBack);
}

#[test]
fn a_command_while_the_bar_has_the_keyboard_gives_it_back_first() {
    assert_eq!(keys(false, false, true, false), Keys::GiveBack);
}

#[test]
fn a_click_elsewhere_while_the_field_is_open_leaves_the_keyboard_there() {
    assert_eq!(keys(true, true, false, false), Keys::Leave);
}

#[test]
fn a_click_on_the_island_while_the_field_is_open_takes_it_back() {
    assert_eq!(keys(true, true, false, true), Keys::Take);
}

#[test]
fn nothing_changes_when_the_bar_already_has_what_it_needs() {
    assert_eq!(keys(true, true, true, false), Keys::Leave);
    assert_eq!(keys(false, false, false, true), Keys::Leave);
}

#[test]
fn a_hold_leaves_the_keyboard_where_it_is() {
    let approval = ApprovalId::new(uuid::Uuid::nil());
    assert!(!gives_back(&RunCommand::Hold {
        approval,
        held: true
    }));
    assert!(gives_back(&RunCommand::Approve { approval }));
}
