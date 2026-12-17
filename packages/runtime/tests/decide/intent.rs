use std::time::Duration;

use anyhow::Result;
use dove_runtime::decide::{Answer, Meant, Undecided, complete, meant};
use tokio::time::Instant;

use crate::fake::{Fake, Reply, chance, chose, paused, yes};

const WAIT: Duration = Duration::from_millis(300);

fn is_complete(reply: Reply) -> Result<(Result<bool, Undecided>, Fake)> {
    let decider = Fake::new(reply);
    let answer = paused()?.block_on(async {
        let by = Instant::now() + WAIT;
        complete(&decider, "send the draft", by.into_std()).await
    });
    Ok((answer, decider))
}

fn meaning(reply: Reply) -> Result<(Result<Meant, Undecided>, Fake)> {
    let decider = Fake::new(reply);
    let answer = paused()?.block_on(async {
        let by = Instant::now() + WAIT;
        meant(
            &decider,
            "send the draft",
            "no, to the whole team",
            by.into_std(),
        )
        .await
    });
    Ok((answer, decider))
}

#[test]
fn words_are_a_whole_request_only_when_the_decider_is_sure() -> Result<()> {
    let (sure, decider) = is_complete(yes(0.9)?)?;
    assert_eq!(sure, Ok(true));
    assert_eq!(is_complete(yes(0.8)?)?.0, Ok(true));
    assert_eq!(is_complete(yes(0.79)?)?.0, Ok(false));
    assert_eq!(
        is_complete(Reply::Answers(vec![Answer::Declined]))?.0,
        Ok(false)
    );

    let asked = decider.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked.first().map(|asked| asked.kinds.clone()),
        Some(vec!["yes or no"])
    );
    assert!(
        asked
            .iter()
            .all(|asked| asked.about.contains("send the draft"))
    );
    Ok(())
}

#[test]
fn an_answer_of_another_kind_or_count_is_not_read() -> Result<()> {
    assert_eq!(is_complete(chose(0, 0.9)?)?.0, Err(Undecided::Unreadable));
    let two = Reply::Answers(vec![
        Answer::YesNo { yes: chance(0.9)? },
        Answer::YesNo { yes: chance(0.9)? },
    ]);
    assert_eq!(is_complete(two)?.0, Err(Undecided::Unreadable));
    assert_eq!(
        is_complete(Reply::Answers(Vec::new()))?.0,
        Err(Undecided::Unreadable)
    );
    assert_eq!(
        is_complete(Reply::Fails(Undecided::Failed))?.0,
        Err(Undecided::Failed)
    );
    Ok(())
}

#[test]
fn a_decider_that_never_answers_is_given_up_on_at_the_deadline() -> Result<()> {
    let decider = Fake::new(Reply::Never);
    let (answer, waited) = paused()?.block_on(async {
        let start = Instant::now();
        let answer = complete(&decider, "send the draft", (start + WAIT).into_std()).await;
        (answer, start.elapsed())
    });
    assert_eq!(answer, Err(Undecided::Late));
    assert_eq!(waited, WAIT);

    let (answer, _) = meaning(Reply::Never)?;
    assert_eq!(answer, Err(Undecided::Late));
    Ok(())
}

#[test]
fn new_speech_is_read_as_a_correction_a_new_request_a_stop_or_unrelated() -> Result<()> {
    let expected = [
        Meant::Correction,
        Meant::NewRequest,
        Meant::Stop,
        Meant::Unrelated,
    ];
    for (chosen, meant) in expected.into_iter().enumerate() {
        assert_eq!(meaning(chose(chosen, 0.9)?)?.0, Ok(meant));
    }
    let (_, decider) = meaning(chose(0, 0.9)?)?;
    let asked = decider.asked();
    let Some(asked) = asked.first() else {
        anyhow::bail!("nothing asked");
    };
    assert_eq!(asked.kinds, ["choice"]);
    assert_eq!(
        asked.choices,
        [["correction", "new request", "stop", "unrelated"]]
    );
    assert!(asked.about.contains("send the draft"));
    assert!(asked.about.contains("no, to the whole team"));
    Ok(())
}

#[test]
fn a_reading_the_decider_is_unsure_of_is_not_acted_on() -> Result<()> {
    assert_eq!(meaning(chose(2, 0.6)?)?.0, Ok(Meant::Stop));
    assert_eq!(meaning(chose(2, 0.59)?)?.0, Err(Undecided::Unsure));
    assert_eq!(
        meaning(Reply::Answers(vec![Answer::Declined]))?.0,
        Err(Undecided::Unsure)
    );
    assert_eq!(meaning(chose(4, 0.9)?)?.0, Err(Undecided::Unreadable));
    assert_eq!(meaning(yes(0.9)?)?.0, Err(Undecided::Unreadable));
    Ok(())
}
