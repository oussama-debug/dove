//! The session with time made up: a provider played by the test answers each setup at once, and
//! every message out is kept with the time it went.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dove_models::gemini::Ending;
use dove_models::gemini::ear::{
    Act, EarError, IDLE_HANG_UP, Options, PAUSES, PIECE_BYTES, STOP_WAIT, Session,
};
use dove_runtime::ear::{Heard, Order, Phrase, Vocabulary, Why};
use serde_json::Value;

use crate::ear::voice::{self, audio, interim, kind, last, stretch, usage};

/// The provider closes a connection that sent nothing for this long.
const PROVIDER_IDLE: Duration = Duration::from_secs(120);

struct Provider {
    session: Session,
    start: Instant,
    /// Every message out, with when it went.
    sent: Vec<(Instant, Value)>,
    told: Vec<Heard>,
    dials: Vec<Instant>,
    hang_ups: Vec<Instant>,
    open: bool,
    spent: u64,
    ended: bool,
    /// Whether a setup is answered at once.
    answers: bool,
}

impl Provider {
    fn new() -> Self {
        let options = Arc::new(Options::default());
        Self {
            session: Session::new(options, Vocabulary::from_iter(["Ortiz"])),
            start: Instant::now(),
            sent: Vec::new(),
            told: Vec::new(),
            dials: Vec::new(),
            hang_ups: Vec::new(),
            open: false,
            spent: 0,
            ended: false,
            answers: true,
        }
    }

    fn at(&self, millis: u64) -> Instant {
        self.start + Duration::from_millis(millis)
    }

    fn play(&mut self, acts: Vec<Act>, now: Instant) {
        let mut queue = VecDeque::from(acts);
        while let Some(act) = queue.pop_front() {
            match act {
                Act::Dial => {
                    self.dials.push(now);
                    self.open = true;
                    queue.extend(self.session.dialed(now));
                }
                Act::Send(text) => {
                    assert!(self.open, "sent with no connection");
                    let message: Value =
                        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}"));
                    let setup = kind(&message) == "setup";
                    self.sent.push((now, message));
                    if setup && self.answers {
                        queue.extend(self.session.heard(&voice::ready(), now));
                    }
                }
                Act::Tell(heard) => self.told.push(heard),
                Act::HangUp => {
                    self.open = false;
                    self.hang_ups.push(now);
                }
                Act::Spent(cost) => self.spent += cost.micros(),
                Act::End => self.ended = true,
            }
        }
    }

    /// Feeds `millis` of sound from `from`, looking at the time after each piece.
    fn sound(&mut self, from: u64, millis: u64, loud: bool) {
        for piece in stretch(self.at(from), millis, loud) {
            let now = piece.at();
            let acts = self.session.order(Order::Sound(piece), now);
            self.play(acts, now);
            let acts = self.session.tick(now);
            self.play(acts, now);
        }
    }

    fn hear(&mut self, message: &str, at: u64) {
        let now = self.at(at);
        let acts = self.session.heard(message, now);
        self.play(acts, now);
    }

    fn lose(&mut self, ending: &Ending, at: u64) {
        let now = self.at(at);
        self.open = false;
        let acts = self.session.lost(ending, now);
        self.play(acts, now);
    }

    fn tick(&mut self, at: u64) {
        let now = self.at(at);
        let acts = self.session.tick(now);
        self.play(acts, now);
    }

    fn kinds(&self) -> Vec<&str> {
        self.sent.iter().map(|(_, message)| kind(message)).collect()
    }

    fn since(&self, at: Instant) -> Duration {
        at.duration_since(self.start)
    }
}

fn closed(code: u16, reason: &str) -> Ending {
    Ending::Closed {
        code,
        reason: reason.to_owned(),
    }
}

/// One start mark, `audio` pieces, one end mark.
fn one_utterance(kinds: &[&str]) -> bool {
    matches!(kinds, ["activityStart", middle @ .., "activityEnd"]
        if !middle.is_empty() && middle.iter().all(|k| *k == "audio"))
}

#[test]
fn speech_goes_out_after_the_setup_marked_at_both_ends_in_100_ms_pieces() {
    let mut provider = Provider::new();
    provider.sound(0, 1_000, false);
    assert!(provider.dials.is_empty(), "silence opened a connection");
    provider.sound(1_000, 1_000, true);
    provider.sound(2_000, 3_000, false);

    assert_eq!(
        provider
            .dials
            .iter()
            .map(|&at| provider.since(at))
            .collect::<Vec<_>>(),
        [Duration::from_secs(1)],
        "one connection, opened when speech started"
    );
    let kinds = provider.kinds();
    assert_eq!(kinds.first(), Some(&"setup"));
    assert!(one_utterance(&kinds[1..]), "{kinds:?}");
    let Some((_, setup)) = provider.sent.first() else {
        panic!("nothing sent");
    };
    assert_eq!(
        setup.pointer("/setup/inputAudioTranscription/customVocabulary"),
        Some(&serde_json::json!(["Ortiz"]))
    );
    assert_eq!(
        setup.pointer("/setup/realtimeInputConfig/automaticActivityDetection/disabled"),
        Some(&Value::Bool(true))
    );

    let pieces: Vec<Vec<u8>> = provider
        .sent
        .iter()
        .filter(|(_, m)| kind(m) == "audio")
        .map(|(_, m)| audio(m))
        .collect();
    let (Some(end), whole) = pieces
        .split_last()
        .map_or((None, &[][..]), |(l, w)| (Some(l), w))
    else {
        panic!("no sound sent");
    };
    assert!(whole.iter().all(|p| p.len() == PIECE_BYTES));
    assert!(!end.is_empty() && end.len() <= PIECE_BYTES);
    let total: usize = pieces.iter().map(Vec::len).sum();
    // 300 ms of lead-in, the second of speech, and the 550 ms of pause before its end was heard.
    assert!(
        (9_600 + 32_000 + 17_600..=11_200 + 32_000 + 17_600).contains(&total),
        "the lead-in, the speech and the pause before its end, and no more silence: {total} bytes"
    );
}

#[test]
fn interims_and_finals_reach_the_listener_in_order_stamped_with_when_speech_began() {
    let mut provider = Provider::new();
    provider.sound(0, 500, false);
    provider.sound(500, 1_000, true);
    provider.hear(&interim("open"), 1_200);
    provider.hear(&interim("open the"), 1_400);
    provider.sound(1_500, 1_000, false);
    provider.hear(&last("Open the report."), 2_200);

    let spoken = Some(provider.at(500));
    assert_eq!(
        provider.told,
        [
            Heard::Interim(Phrase::new("open", spoken)),
            Heard::Interim(Phrase::new("open the", spoken)),
            Heard::Final(Phrase::new("Open the report.", spoken)),
        ]
    );
}

#[test]
fn an_idle_session_never_goes_120_s_without_sending_and_opens_again_for_speech() {
    let mut provider = Provider::new();
    provider.sound(0, 1_000, false);
    provider.sound(1_000, 1_000, true);
    provider.sound(2_000, 1_000, false);
    provider.hear(&last("Open Notes."), 3_000);
    provider.sound(3_000, 597_000, false);
    provider.sound(600_000, 1_000, true);
    provider.sound(601_000, 1_000, false);

    assert_eq!(
        provider.dials.len(),
        2,
        "one connection for each time speech came"
    );
    let mut events: Vec<(Instant, &str)> = provider
        .sent
        .iter()
        .map(|(at, _)| (*at, "sent"))
        .chain(provider.hang_ups.iter().map(|&at| (at, "hung up")))
        .collect();
    events.sort_by_key(|&(at, _)| at);
    let mut last_sent = None;
    for (at, what) in events {
        if let Some(before) = last_sent {
            let quiet = at.duration_since(before);
            assert!(
                quiet < PROVIDER_IDLE,
                "{what} after {quiet:?} with nothing sent"
            );
        }
        last_sent = (what == "sent").then_some(at);
    }
    if let Some(before) = last_sent {
        let quiet = provider.at(602_000).duration_since(before);
        assert!(
            quiet < PROVIDER_IDLE,
            "still open after {quiet:?} with nothing sent"
        );
    }
    let silence: Vec<&str> = provider
        .sent
        .iter()
        .filter(|(at, _)| (provider.at(5_000)..provider.at(600_000)).contains(at))
        .map(|(_, m)| kind(m))
        .collect();
    assert_eq!(silence, Vec::<&str>::new(), "silence was sent");
}

#[test]
fn a_temporary_close_reconnects_with_growing_pauses_and_sends_the_utterance_again() {
    let mut provider = Provider::new();
    provider.sound(0, 500, false);
    provider.sound(500, 1_000, true);
    let first = provider.sent.clone();
    provider.lose(&closed(1011, ""), 1_500);
    assert_eq!(provider.dials.len(), 2, "the first try again is at once");
    let again: Vec<&Value> = provider.sent[first.len()..]
        .iter()
        .map(|(_, m)| m)
        .collect();
    let before: Vec<&Value> = first.iter().map(|(_, m)| m).collect();
    assert_eq!(
        again, before,
        "the same setup, mark and sound, from the start"
    );

    let mut at = 1_500;
    for (losses, pause) in PAUSES.iter().enumerate().skip(1) {
        provider.lose(&closed(1011, ""), at);
        let dials = provider.dials.len();
        let pause = u64::try_from(pause.as_millis()).unwrap_or(u64::MAX);
        provider.tick(at + pause - 10);
        assert_eq!(
            provider.dials.len(),
            dials,
            "loss {losses}: tried before its pause"
        );
        at += pause;
        provider.tick(at);
        assert_eq!(
            provider.dials.len(),
            dials + 1,
            "loss {losses}: no try after its pause"
        );
    }
    assert!(!provider.ended);
    provider.lose(&closed(1011, ""), at);
    assert!(provider.ended);
    assert_eq!(
        provider.told.last(),
        Some(&Heard::Ended(Why::Failed(EarError::Busy)))
    );
}

#[test]
fn a_permanent_close_ends_the_session_with_its_kind_only() {
    for (ending, error) in [
        (Ending::Answered { status: 401 }, EarError::KeyRefused),
        (closed(1007, "bad field"), EarError::BadSetup),
        (closed(1008, "made-up policy words"), EarError::Unexpected),
    ] {
        let mut provider = Provider::new();
        provider.sound(0, 500, true);
        provider.lose(&ending, 500);
        assert_eq!(
            provider.told,
            [Heard::Ended(Why::Failed(error))],
            "{ending:?}"
        );
        assert!(provider.ended && !provider.open);
        let sent = provider.sent.len();
        provider.sound(500, 2_000, true);
        assert_eq!((provider.sent.len(), provider.dials.len()), (sent, 1));
    }
}

#[test]
fn after_the_providers_idle_close_only_speech_opens_a_connection() {
    let mut provider = Provider::new();
    provider.sound(0, 1_000, true);
    provider.sound(1_000, 1_000, false);
    provider.hear(&last("Hello."), 2_000);
    provider.lose(
        &closed(1008, "Session closed due to client inactivity."),
        2_100,
    );
    provider.sound(2_100, 5_000, false);
    assert_eq!(provider.dials.len(), 1);
    provider.sound(7_100, 500, true);
    assert_eq!(provider.dials.len(), 2);
    assert!(!provider.ended);
}

#[test]
fn speech_said_while_the_connection_opens_is_all_sent_as_one_utterance() {
    let mut provider = Provider::new();
    provider.answers = false;
    provider.sound(0, 600, true);
    provider.sound(600, 800, false);
    provider.sound(1_400, 600, true);
    assert_eq!(
        provider.kinds(),
        ["setup"],
        "sent before the setup was taken"
    );
    provider.hear(&voice::ready(), 2_000);
    provider.sound(2_000, 1_000, false);
    let kinds = provider.kinds();
    assert!(one_utterance(&kinds[1..]), "{kinds:?}");
    let total: usize = provider.sent.iter().map(|(_, m)| audio(m).len()).sum();
    assert!(total >= 64_000, "only {total} bytes of two seconds sent");
}

#[test]
fn a_stop_marks_the_end_and_waits_for_the_last_words() {
    let mut provider = Provider::new();
    provider.sound(0, 1_000, true);
    let stop = provider.session.order(Order::Stop, provider.at(1_000));
    provider.play(stop, provider.at(1_000));
    assert_eq!(provider.kinds().last(), Some(&"activityEnd"));
    assert!(!provider.ended);
    provider.hear(&last("Done."), 1_300);
    provider.tick(1_300);
    assert_eq!(
        provider.told,
        [
            Heard::Final(Phrase::new("Done.", Some(provider.at(0)))),
            Heard::Ended(Why::Stopped),
        ]
    );
    assert!(provider.ended && !provider.open);

    let mut provider = Provider::new();
    provider.sound(0, 1_000, true);
    let stop = provider.session.order(Order::Stop, provider.at(1_000));
    provider.play(stop, provider.at(1_000));
    let wait = u64::try_from(STOP_WAIT.as_millis()).unwrap_or(u64::MAX);
    provider.tick(1_000 + wait - 10);
    assert!(!provider.ended);
    provider.tick(1_000 + wait);
    assert_eq!(provider.told, [Heard::Ended(Why::Stopped)]);
}

#[test]
fn listening_is_paid_from_the_usage_report_or_estimated_when_none_comes() {
    let mut provider = Provider::new();
    provider.sound(0, 1_000, true);
    provider.sound(1_000, 1_000, false);
    provider.hear(&usage(40, 10), 2_000);
    provider.hear(&last("Hi."), 2_000);
    let millis = u64::try_from(IDLE_HANG_UP.as_millis()).unwrap_or(u64::MAX);
    provider.tick(2_000 + millis);
    // 40 sound tokens at 2.50 and 10 text tokens at 15.00 per million: 250 millionths of a dollar.
    assert_eq!(provider.spent, 250);
    assert!(!provider.open);

    let mut provider = Provider::new();
    provider.sound(0, 1_000, true);
    provider.sound(1_000, 1_000, false);
    provider.hear(&last("Hi."), 2_000);
    provider.tick(2_000 + millis);
    assert!(
        provider.spent > 0,
        "the connection that gave no count cost nothing"
    );
}
