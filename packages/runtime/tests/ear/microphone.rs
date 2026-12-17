use std::time::Instant;

use anyhow::{Result, bail};
use dove_runtime::ear::{Captured, MicrophoneFault, Sound, capture};

fn block_on<F: Future>(future: F) -> Result<F::Output> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .build()?
        .block_on(future))
}

fn piece(first: u8) -> Result<Captured> {
    Ok(Captured::Sound(Sound::new(vec![first, 0], Instant::now())?))
}

#[test]
fn pieces_come_in_order_then_the_failure_that_ended_them() -> Result<()> {
    let (mut capture, tap) = capture();
    assert!(tap.tell(piece(1)?));
    assert!(tap.tell(piece(2)?));
    assert!(tap.tell(Captured::Failed(MicrophoneFault::NotAllowed)));
    drop(tap);
    let heard = block_on(async {
        let mut heard = Vec::new();
        while let Some(captured) = capture.next().await {
            heard.push(captured);
        }
        heard
    })?;
    let [
        Captured::Sound(first),
        Captured::Sound(second),
        Captured::Failed(MicrophoneFault::NotAllowed),
    ] = heard.as_slice()
    else {
        bail!("unexpected: {heard:?}");
    };
    assert_eq!(first.bytes(), [1, 0]);
    assert_eq!(second.bytes(), [2, 0]);
    Ok(())
}

#[test]
fn a_listener_far_behind_loses_the_newest_pieces_and_never_holds_the_microphone_up() -> Result<()> {
    let (mut capture, tap) = capture();
    for _ in 0..10_000 {
        assert!(tap.tell(piece(1)?));
    }
    drop(tap);
    let count = block_on(async {
        let mut count = 0_usize;
        while capture.next().await.is_some() {
            count += 1;
        }
        count
    })?;
    assert!(count < 10_000, "{count}");
    Ok(())
}

#[test]
fn a_dropped_capture_tells_the_microphone_to_stop() -> Result<()> {
    let (capture, tap) = capture();
    assert!(!tap.closed());
    drop(capture);
    assert!(tap.closed());
    assert!(!tap.tell(piece(1)?));
    Ok(())
}
