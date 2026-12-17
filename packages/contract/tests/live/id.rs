use dove_contract::live::{CallId, LANES, LaneId, RequestId, ScreenVersion};

#[test]
fn requests_count_up_from_one() {
    assert_eq!(RequestId::FIRST.get(), 1);
    assert_eq!(RequestId::FIRST.next().get(), 2);
    assert!(RequestId::FIRST < RequestId::FIRST.next());
    assert_eq!(size_of::<Option<RequestId>>(), size_of::<u64>());
    assert_eq!(RequestId::from_number(2), Some(RequestId::FIRST.next()));
    assert_eq!(RequestId::from_number(0), None);
}

#[test]
fn lanes_are_the_front_and_three_behind() {
    let lanes: Vec<LaneId> = LaneId::all().collect();
    assert_eq!(lanes.len(), LANES);
    assert_eq!(lanes.first(), Some(&LaneId::FRONT));
    assert!(LaneId::FRONT.is_front());
    assert_eq!(
        lanes.iter().filter(|lane| lane.is_front()).count(),
        1,
        "only one lane is in front"
    );
    assert_eq!(LaneId::new(LANES), None);
    assert_eq!(LaneId::new(256), None);
    assert_eq!(LaneId::new(3).map(LaneId::index), Some(3));
}

#[test]
fn a_later_screen_version_is_larger() {
    assert_eq!(ScreenVersion::NONE.get(), 0);
    assert!(ScreenVersion::NONE < ScreenVersion::NONE.next());
}

#[test]
fn call_ids_are_short_visible_ascii() {
    assert!(CallId::try_from("call_7Hq2").is_ok());
    assert!(CallId::try_from("").is_err());
    assert!(CallId::try_from("call 7").is_err());
    assert!(CallId::try_from("é").is_err());
    assert!(CallId::try_from("a".repeat(129).as_str()).is_err());
}
