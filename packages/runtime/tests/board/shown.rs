use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use dove_contract::live::{LaneId, RequestId};
use dove_runtime::board::{Effect, Input, Report, Thought, Turn, Words};

use crate::support::words;

const PLANTED: &str = "Lighthouse";

#[test]
fn what_the_person_and_the_planner_say_is_never_printed() -> Result<()> {
    let said = Words::from(format!("{PLANTED} is open"));
    let thought = Input::Thought {
        lane: LaneId::FRONT,
        request: RequestId::FIRST,
        thought: Thought::Said(said.clone()),
    };
    let ask = Input::Ask {
        words: words(&format!("open {PLANTED}"))?,
        at: Instant::now(),
    };
    let think = Effect::Think {
        lane: LaneId::FRONT,
        request: RequestId::FIRST,
        turn: Turn::Begin {
            words: Arc::new(words(&format!("open {PLANTED}"))?),
        },
    };
    let report = Effect::Report(Report::Said {
        request: RequestId::FIRST,
        words: said,
    });
    let printed = format!("{thought:?} {ask:?} {think:?} {report:?}");
    assert!(!printed.contains(PLANTED), "{printed}");
    assert!(printed.contains("Words("), "{printed}");
    Ok(())
}
