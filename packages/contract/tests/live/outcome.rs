use dove_contract::live::{NotSent, Outcome, Refusal, ScreenVersion};

#[test]
fn only_a_sent_call_may_have_acted() {
    let acted = [
        Outcome::Done {
            seen: ScreenVersion::NONE.next(),
        },
        Outcome::Unanswered,
    ];
    let untouched = [
        Outcome::Refused(Refusal::NeverTouched),
        Outcome::Refused(Refusal::Secret),
        Outcome::NotSent(NotSent::Gone),
        Outcome::NotSent(NotSent::Changed),
        Outcome::NotSent(NotSent::TimedOut),
        Outcome::NotSent(NotSent::NotAllowed),
        Outcome::NotSent(NotSent::PersonActing),
        Outcome::Invalid,
        Outcome::Cancelled,
    ];
    assert!(acted.iter().all(|outcome| outcome.may_have_acted()));
    assert!(untouched.iter().all(|outcome| !outcome.may_have_acted()));
}
