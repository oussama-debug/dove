use dove_runtime::decide::{About, Choices, Levels, Probability, Question, Questions, Unaskable};

fn texts(count: usize) -> Vec<Box<str>> {
    (0..count).map(|at| at.to_string().into()).collect()
}

#[test]
fn questions_outside_the_limits_are_refused() {
    assert_eq!(Questions::try_from(Vec::new()), Err(Unaskable::Questions));
    let many: Vec<Question> = (0..=Questions::MOST)
        .map(|_| Question::YesNo {
            ask: "Is it?".into(),
        })
        .collect();
    assert_eq!(Questions::try_from(many), Err(Unaskable::Questions));

    assert_eq!(Choices::try_from(texts(1)), Err(Unaskable::Choices));
    assert_eq!(Choices::try_from(texts(256)), Err(Unaskable::Choices));
    assert_eq!(
        Choices::try_from(vec!["stop".into(), "go".into(), "stop".into()]),
        Err(Unaskable::Choices)
    );
    assert!(Choices::try_from(texts(255)).is_ok());

    assert_eq!(Levels::try_from(texts(1)), Err(Unaskable::Levels));
    assert_eq!(Levels::try_from(texts(11)), Err(Unaskable::Levels));
    assert!(Levels::try_from(texts(10)).is_ok());

    assert!(Probability::try_from(1.5).is_err());
    assert!(Probability::try_from(-0.1).is_err());
    assert!(Probability::try_from(f64::NAN).is_err());
}

#[test]
fn what_a_question_is_about_is_never_printed() {
    let about = About::from("Lighthouse at noon".to_owned());
    let printed = format!("{about:?}");
    assert!(!printed.contains("Lighthouse"), "{printed}");
}
