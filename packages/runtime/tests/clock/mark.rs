use std::time::{Duration, Instant};

use dove_runtime::clock::{Mark, Timeline};

#[test]
fn each_start_pairs_only_with_its_own_end() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut timeline = Timeline::default();
    timeline.record(Mark::Observed, at(0));
    timeline.record(Mark::ActSent, at(10));
    timeline.record(Mark::Observed, at(130));
    timeline.record(Mark::ActSent, at(200));
    timeline.record(Mark::Observed, at(360));
    timeline.record(Mark::ActSent, at(400));
    timeline.record(Mark::ActSent, at(450));
    timeline.record(Mark::Observed, at(480));
    timeline.record(Mark::ActSent, at(500));

    assert_eq!(
        timeline.spans(Mark::ActSent, Mark::Observed),
        [
            Duration::from_millis(120),
            Duration::from_millis(160),
            Duration::from_millis(30)
        ],
        "an end before any start, and a start with no end, count for nothing"
    );
    assert!(timeline.spans(Mark::StopAsked, Mark::Stopped).is_empty());
}
