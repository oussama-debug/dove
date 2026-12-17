//! What every model adapter must do, run against a far end the test scripts. An adapter's tests
//! call each function here with a fresh `Bench`; the fake passes them, so a new adapter needs no engine change.

use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use dove_contract::run::Role;
use dove_contract::value::Around;

use crate::ports::{
    CallId, Cut, Dollars, Effect, Entry, Model, ModelError, Outcome, Place, Said, Screen, Session,
    Shown, Step, Target, Text, Thousandths, Turn,
};

const WAIT: Duration = Duration::from_secs(2);
/// Nothing more should arrive: how long to listen before saying so.
const QUIET: Duration = Duration::from_millis(200);

/// How the far end answers the next turn it receives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Plan {
        steps: Vec<Step>,
        cost: Dollars,
    },
    /// The request is done, in the model's words.
    Done {
        summary: Text,
    },
    Refuse,
    /// The connection drops right after the turn arrives, and the session can be resumed; the next answer follows the resume.
    DropThenResume,
    /// The connection drops and cannot be resumed.
    DropForGood,
    /// A plan that leaves the far end only after it has been told to cancel, as when the two cross on the wire.
    PlanAfterCancel {
        steps: Vec<Step>,
    },
}

/// What the far end received, in our terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Received {
    Words(Text),
    Settled(CallId, Outcome, Option<Screen>),
    Cancelled,
}

pub trait Bench {
    fn model(&self) -> Box<dyn Model>;
    fn will(&self, answer: Answer);
    fn received(&self) -> Vec<Received>;
}

fn open(bench: &dyn Bench) -> (Box<dyn Session>, Receiver<Said>) {
    let (tell, heard) = mpsc::channel();
    let hear = Box::new(move |said| {
        // The test may have ended and dropped the receiver; nothing is waiting for it then.
        let _ = tell.send(said);
    });
    let session = match bench.model().open(hear) {
        Ok(session) => session,
        Err(e) => panic!("the session did not open: {e}"),
    };
    assert_eq!(
        next(&heard),
        Said::Ready,
        "the first word heard is not Ready"
    );
    (session, heard)
}

fn sentence(words: &str) -> Turn {
    Turn::Words {
        words: Text::new(words.to_owned()),
        front: None,
        elements: vec![Shown {
            number: 1,
            role: Role::Button,
            label: Some(Text::new("New note".to_owned())),
            around: Around::none(),
            place: None,
        }],
        lists: Vec::new(),
        whole: true,
        cut: Cut::default(),
    }
}

/// "Open Jotter, make a new note, type buy milk": one answer, through a window the first step opens.
fn plan() -> Vec<Step> {
    vec![
        Step::OpenApp {
            name: Text::new("Jotter".to_owned()),
        },
        Step::Press {
            target: Target::Named(Text::new("New Note".to_owned())),
            effect: Effect::Plain,
        },
        Step::Type {
            target: Entry::Focused,
            words: Text::new("buy milk".to_owned()),
        },
        Step::Return {
            target: Entry::Focused,
            effect: Effect::Plain,
        },
        Step::Press {
            target: Target::Element(1),
            effect: Effect::Plain,
        },
        Step::Point {
            target: Target::At(Place {
                picture: 1,
                x: thousandths(500),
                y: thousandths(250),
                what: Text::new("the note".to_owned()),
            }),
        },
    ]
}

fn thousandths(value: u16) -> Thousandths {
    match Thousandths::new(value) {
        Some(t) => t,
        None => panic!("{value} is past 1000"),
    }
}

fn next(heard: &Receiver<Said>) -> Said {
    match heard.recv_timeout(WAIT) {
        Ok(said) => said,
        Err(e) => panic!("nothing was heard: {e}"),
    }
}

fn rest(heard: &Receiver<Said>) -> Vec<Said> {
    let mut all = Vec::new();
    while let Ok(said) = heard.recv_timeout(QUIET) {
        all.push(said);
    }
    all
}

fn send(session: &mut dyn Session, turn: Turn) {
    if let Err(e) = session.send(turn) {
        panic!("the turn was not sent: {e}");
    }
}

fn plans(all: &[Said]) -> usize {
    all.iter()
        .filter(|s| matches!(s, Said::Plan { .. }))
        .count()
}

pub fn answers_a_sentence_with_a_plan_and_its_cost(bench: &dyn Bench) {
    bench.will(Answer::Plan {
        steps: plan(),
        cost: Dollars::from_micros(1_200),
    });
    let (mut session, heard) = open(bench);
    send(
        session.as_mut(),
        sentence("start a note that says buy milk"),
    );
    let Said::Plan { steps, .. } = next(&heard) else {
        panic!("the first answer is not a plan");
    };
    assert_eq!(steps, plan());
    assert_eq!(next(&heard), Said::Used(Dollars::from_micros(1_200)));
    assert_eq!(
        bench.received(),
        vec![Received::Words(Text::new(
            "start a note that says buy milk".to_owned()
        ))]
    );
}

pub fn settling_a_plan_reaches_the_far_end(bench: &dyn Bench) {
    bench.will(Answer::Plan {
        steps: plan(),
        cost: Dollars::from_micros(1_000),
    });
    let (mut session, heard) = open(bench);
    send(session.as_mut(), sentence("new note"));
    let Said::Plan { call, .. } = next(&heard) else {
        panic!("the first answer is not a plan");
    };
    let outcome = Outcome::Failed {
        at: 1,
        why: crate::ports::Why::Changed,
    };
    if let Err(e) = session.settle(call.clone(), outcome, None) {
        panic!("the plan was not settled: {e}");
    }
    rest(&heard);
    assert!(
        bench
            .received()
            .contains(&Received::Settled(call, outcome, None))
    );
}

/// A screen alone waits for more; a settlement that carries the new screen completes the turn, and
/// the next answer starts from that screen.
pub fn answers_only_after_a_turn_completes(bench: &dyn Bench) {
    for _ in 0..2 {
        bench.will(Answer::Plan {
            steps: plan(),
            cost: Dollars::from_micros(1_000),
        });
    }
    let (mut session, heard) = open(bench);
    let screen = Screen {
        front: None,
        elements: Vec::new(),
        lists: Vec::new(),
        whole: true,
        cut: Cut::default(),
    };
    send(
        session.as_mut(),
        Turn::Screen {
            front: None,
            elements: Vec::new(),
            lists: Vec::new(),
            whole: true,
            cut: Cut::default(),
        },
    );
    assert_eq!(plans(&rest(&heard)), 0, "a bare screen is answered");
    send(session.as_mut(), sentence("new note"));
    let Said::Plan { call, .. } = next(&heard) else {
        panic!("the words were not answered with a plan");
    };
    if let Err(e) = session.settle(call.clone(), Outcome::Done, Some(screen.clone())) {
        panic!("the plan was not settled: {e}");
    }
    assert_eq!(
        plans(&rest(&heard)),
        1,
        "the settlement with its screen is not answered"
    );
    assert!(
        bench
            .received()
            .contains(&Received::Settled(call, Outcome::Done, Some(screen)))
    );
}

pub fn a_cancelled_answer_is_never_heard(bench: &dyn Bench) {
    bench.will(Answer::PlanAfterCancel { steps: plan() });
    let (mut session, heard) = open(bench);
    send(session.as_mut(), sentence("new note"));
    session.cancel();
    assert_eq!(plans(&rest(&heard)), 0);
    assert!(bench.received().contains(&Received::Cancelled));
}

pub fn a_dropped_connection_resumes_and_never_acts_twice(bench: &dyn Bench) {
    bench.will(Answer::DropThenResume);
    bench.will(Answer::Plan {
        steps: plan(),
        cost: Dollars::from_micros(1_000),
    });
    let (mut session, heard) = open(bench);
    send(session.as_mut(), sentence("new note"));
    let all = rest(&heard);
    assert_eq!(plans(&all), 1, "{all:?}");
    let words = bench
        .received()
        .iter()
        .filter(|r| matches!(r, Received::Words(_)))
        .count();
    assert_eq!(words, 1, "the sentence reached the far end more than once");
}

pub fn a_connection_lost_for_good_is_said_and_closes_the_session(bench: &dyn Bench) {
    bench.will(Answer::DropForGood);
    let (mut session, heard) = open(bench);
    send(session.as_mut(), sentence("new note"));
    assert_eq!(next(&heard), Said::Failed(ModelError::Dropped));
    assert_eq!(session.send(sentence("new note")), Err(ModelError::Closed));
}

pub fn a_refusal_is_said_and_nothing_acts(bench: &dyn Bench) {
    bench.will(Answer::Refuse);
    let (mut session, heard) = open(bench);
    send(session.as_mut(), sentence("new note"));
    let all = rest(&heard);
    assert!(all.contains(&Said::Failed(ModelError::Refused)), "{all:?}");
    assert_eq!(plans(&all), 0);
}

pub fn ready_is_heard_first_and_never_again(bench: &dyn Bench) {
    bench.will(Answer::DropThenResume);
    bench.will(Answer::Plan {
        steps: plan(),
        cost: Dollars::from_micros(1_000),
    });
    let (mut session, heard) = open(bench);
    send(session.as_mut(), sentence("new note"));
    let all = rest(&heard);
    assert!(!all.contains(&Said::Ready), "{all:?}");
    assert_eq!(plans(&all), 1, "{all:?}");
}
