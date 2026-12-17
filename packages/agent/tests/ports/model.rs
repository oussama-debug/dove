use dove_agent::ports::{Said, Text};

#[test]
fn the_persons_words_never_show_in_a_log() {
    let shown = format!("{:?}", Said::Heard(Text::new("my card is 4111".to_owned())));
    assert!(!shown.contains("4111"), "{shown}");
}
