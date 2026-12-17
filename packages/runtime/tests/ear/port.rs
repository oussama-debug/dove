use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use dove_runtime::ear::{
    Closed, EarError, HalfSample, Heard, Next, Order, Phrase, Sound, Vocabulary, Why, session,
};

const PLANTED: &str = "Lighthouse";

fn block_on<F: Future>(future: F) -> Result<F::Output> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .build()?
        .block_on(future))
}

#[test]
fn sound_is_whole_samples_and_knows_how_long_it_lasts() -> Result<()> {
    let at = Instant::now();
    assert_eq!(Sound::new(vec![0; 3], at).err(), Some(HalfSample));
    let sound = Sound::new(vec![0; 3_200], at)?;
    assert_eq!(sound.duration(), Duration::from_millis(100));
    assert_eq!(sound.at(), at);
    let sound = Sound::new(vec![0x34, 0x12, 0xff, 0xff], at)?;
    assert_eq!(sound.samples().collect::<Vec<_>>(), [0x1234, -1]);
    Ok(())
}

#[test]
fn words_and_sound_are_never_printed() -> Result<()> {
    let printed = [
        format!("{:?}", Phrase::new(format!("open {PLANTED}"), None)),
        format!("{:?}", Vocabulary::from_iter([PLANTED])),
        format!("{:?}", Heard::Final(Phrase::new(PLANTED, None))),
        format!(
            "{:?}",
            Order::Sound(Sound::new(PLANTED.as_bytes().to_vec(), Instant::now())?)
        ),
    ];
    for text in printed {
        assert!(!text.contains(PLANTED), "{text}");
        assert!(!text.contains("76"), "a byte of the sound in {text}");
    }
    Ok(())
}

#[test]
fn orders_reach_the_ear_in_order_and_a_dropped_listener_is_seen() -> Result<()> {
    let (listening, feed) = session();
    let at = Instant::now();
    listening.hear(Sound::new(vec![1, 0], at)?)?;
    listening.vocabulary(Vocabulary::from_iter(["Priya Raman"]))?;
    listening.stop()?;
    let wait = Duration::from_millis(1);
    let Next::Order(Order::Sound(sound)) = feed.next(wait) else {
        bail!("not the sound");
    };
    assert_eq!(sound.bytes(), [1, 0]);
    let Next::Order(Order::Vocabulary(words)) = feed.next(Duration::ZERO) else {
        bail!("not the vocabulary");
    };
    assert_eq!(words.terms().collect::<Vec<_>>(), ["Priya Raman"]);
    assert!(matches!(feed.next(wait), Next::Order(Order::Stop)));
    assert!(matches!(feed.next(Duration::ZERO), Next::Quiet));
    drop(listening);
    assert!(matches!(feed.next(wait), Next::Dropped));
    assert!(!feed.tell(Heard::Ended(Why::Stopped)), "nobody listens");
    Ok(())
}

#[test]
fn nothing_is_heard_after_the_end() -> Result<()> {
    let (mut listening, feed) = session();
    assert!(feed.tell(Heard::Interim(Phrase::new("op", None))));
    assert!(feed.tell(Heard::Ended(Why::Stopped)));
    assert!(feed.tell(Heard::Final(Phrase::new("open", None))));
    let heard = block_on(async {
        let mut all = Vec::new();
        while let Some(heard) = listening.heard().await {
            all.push(heard);
        }
        all
    })?;
    assert_eq!(
        heard,
        [
            Heard::Interim(Phrase::new("op", None)),
            Heard::Ended(Why::Stopped)
        ]
    );
    assert_eq!(listening.stop(), Ok(()), "the ear end still stands");
    drop(feed);
    assert_eq!(listening.stop(), Err(Closed));
    Ok(())
}

#[test]
fn an_ear_that_goes_without_a_word_ends_the_session_as_unexpected() -> Result<()> {
    let (mut listening, feed) = session();
    drop(feed);
    let heard = block_on(async { (listening.heard().await, listening.heard().await) })?;
    assert_eq!(
        heard,
        (Some(Heard::Ended(Why::Failed(EarError::Unexpected))), None)
    );
    Ok(())
}
