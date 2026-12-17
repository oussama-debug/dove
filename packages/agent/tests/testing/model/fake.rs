use dove_agent::testing::model::{FakeModel, suite};

#[test]
fn answers_a_sentence_with_a_plan_and_its_cost() {
    suite::answers_a_sentence_with_a_plan_and_its_cost(&FakeModel::default());
}

#[test]
fn settling_a_plan_reaches_the_far_end() {
    suite::settling_a_plan_reaches_the_far_end(&FakeModel::default());
}

#[test]
fn a_cancelled_answer_is_never_heard() {
    suite::a_cancelled_answer_is_never_heard(&FakeModel::default());
}

#[test]
fn a_dropped_connection_resumes_and_never_acts_twice() {
    suite::a_dropped_connection_resumes_and_never_acts_twice(&FakeModel::default());
}

#[test]
fn a_connection_lost_for_good_is_said_and_closes_the_session() {
    suite::a_connection_lost_for_good_is_said_and_closes_the_session(&FakeModel::default());
}

#[test]
fn a_refusal_is_said_and_nothing_acts() {
    suite::a_refusal_is_said_and_nothing_acts(&FakeModel::default());
}

#[test]
fn ready_is_heard_first_and_never_again() {
    suite::ready_is_heard_first_and_never_again(&FakeModel::default());
}

#[test]
fn answers_only_after_a_turn_completes() {
    suite::answers_only_after_a_turn_completes(&FakeModel::default());
}
