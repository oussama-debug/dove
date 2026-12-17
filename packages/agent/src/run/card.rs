use std::time::Duration;

use dove_contract::run::{Answer, RunEvent, Settlement, UnknownAnswer};
use dove_contract::value::{ApprovalId, QuestionId, StepId};

use crate::command::Command;
use crate::policy::Risk;
use crate::ports::Why;
use crate::run::engine::{
    APPROVAL_LIFE, Between, Cx, Effect, HOLD_LIMIT, Run, Talking, Unproven, seconds,
};
use crate::run::halt::End;
use crate::run::step::{After, Pick, Stage, Step};

impl Run {
    /// Takes the step out while `settle` decides; puts it back unless the step or the run ended.
    pub(crate) fn with_step(
        &mut self,
        cx: &mut Cx<'_>,
        settle: impl FnOnce(&mut Self, &mut Step, Stage, &mut Cx<'_>) -> Option<Stage>,
    ) {
        let Some(mut step) = self.step.take() else {
            return;
        };
        let stage = std::mem::replace(&mut step.stage, Stage::Waiting);
        if let Some(stage) = settle(self, &mut step, stage, cx) {
            step.stage = stage;
            self.step = Some(step);
        }
    }

    pub(crate) fn approve(&mut self, approval: ApprovalId, cx: &mut Cx<'_>) {
        // A yes queued after the deadline comes too late: the tick settles the card as run out.
        let now = cx.now.at;
        let open = matches!(&self.step, Some(Step { stage: Stage::Asking { approval: asked, expires, expired: false, .. }, .. }) if *asked == approval && now < *expires);
        if !open {
            return;
        }
        self.carry_on(cx);
        cx.emit(RunEvent::ApprovalSettled {
            run: self.id,
            approval,
            settlement: Settlement::Allowed,
        });
        self.with_step(cx, |_, step, stage, cx| {
            let Stage::Asking { pick, .. } = stage else {
                return Some(stage);
            };
            step.consequence = true;
            step.settled = true;
            cx.out.push(Effect::Guard);
            Some(Stage::Rearming(After::Act(pick)))
        });
    }

    /// The pointer came onto the open card, or left it. Held, its time stands still and it runs out at
    /// its cap; let go, it runs again with the time it had left, never past its cap. It never answers.
    pub(crate) fn hold(&mut self, approval: ApprovalId, held: bool, cx: &mut Cx<'_>) {
        let run = self.id;
        let Some(Step {
            stage:
                Stage::Asking {
                    approval: asked,
                    expires,
                    cap,
                    held: left,
                    expired: false,
                    ..
                },
            ..
        }) = &mut self.step
        else {
            return;
        };
        let now = cx.now;
        if *asked != approval || left.is_some() == held || now.at >= *expires {
            return;
        }
        match left.take() {
            None => {
                *left = Some(expires.saturating_duration_since(now.at));
                *expires = *cap;
            }
            Some(rest) => *expires = (now.at + rest).min(*cap),
        }
        let deadline = expires.saturating_duration_since(now.at);
        cx.emit(RunEvent::ApprovalTimed {
            run,
            approval,
            expires_at_unix_s: now.unix_s.saturating_add(seconds(deadline)),
            held_s: left.map(seconds),
        });
    }

    /// A card's time runs from now, unless it is asked while the talk key is held: then its time
    /// stands still, as under the pointer, until key up. A time past what a clock can hold runs out at
    /// once, and a card that runs out is a no.
    pub(crate) fn asking(
        &self,
        approval: ApprovalId,
        risk: Risk,
        pick: Pick,
        cx: &mut Cx<'_>,
    ) -> Stage {
        let cap = cx.now.at.checked_add(HOLD_LIMIT).unwrap_or(cx.now.at);
        let held = self.holding().then_some(APPROVAL_LIFE);
        if let Some(left) = held {
            cx.emit(RunEvent::ApprovalTimed {
                run: self.id,
                approval,
                expires_at_unix_s: cx.now.unix_s.saturating_add(seconds(HOLD_LIMIT)),
                held_s: Some(seconds(left)),
            });
        }
        Stage::Asking {
            approval,
            expires: cx.now.at.checked_add(self.life()).unwrap_or(cx.now.at),
            cap,
            held,
            expired: false,
            pick,
            risk,
        }
    }

    /// How long a card asked now runs before it is a no.
    pub(crate) fn life(&self) -> Duration {
        if self.holding() {
            HOLD_LIMIT
        } else {
            APPROVAL_LIFE
        }
    }

    /// The talk key is up: a card asked while it was held starts its time now.
    pub(crate) fn unhold(&mut self, cx: &mut Cx<'_>) {
        if let Some(Step {
            stage:
                Stage::Asking {
                    approval,
                    held: Some(_),
                    expired: false,
                    ..
                },
            ..
        }) = &self.step
        {
            let approval = *approval;
            self.hold(approval, false, cx);
        }
    }

    pub(crate) fn deny(&mut self, approval: ApprovalId, cx: &mut Cx<'_>) {
        let asked = matches!(&self.step, Some(Step { stage: Stage::Asking { approval: asked, .. }, .. }) if *asked == approval);
        if asked {
            cx.emit(RunEvent::ApprovalSettled {
                run: self.id,
                approval,
                settlement: Settlement::Denied,
            });
            if let Some(call) = self.call.take() {
                let denied = crate::ports::Outcome::Denied { at: self.rounds.at };
                cx.out
                    .push(Effect::Model(Talking::Settle(call, denied, None)));
            }
            self.stopped(cx);
        }
    }

    /// An answer out of range leaves the question open.
    pub(crate) fn answer(&mut self, question: QuestionId, answer: &Answer, cx: &mut Cx<'_>) {
        let Answer::Choice { index } = answer else {
            return;
        };
        let index = usize::from(*index);
        if self.rounds.question.is_some() {
            return self.model_answered(question, index, cx);
        }
        let open = matches!(&self.step, Some(Step { stage: Stage::Choosing { question: asked, .. }, .. }) if *asked == question);
        if !open {
            return;
        }
        self.carry_on(cx);
        self.with_step(cx, |run, step, stage, cx| {
            let offered = match (&step.command, &stage) {
                (Command::Open { or, .. }, _) => or.len() + 1,
                (_, Stage::Choosing { among, .. }) => among.len(),
                (_, _) => usize::MAX,
            };
            if let Stage::Choosing { none: true, .. } = &stage
                && index == offered
            {
                if let Some(call) = run.call.take() {
                    let failed = crate::ports::Outcome::Failed {
                        at: step.at,
                        why: Why::Unclear,
                    };
                    cx.out
                        .push(Effect::Model(Talking::Settle(call, failed, None)));
                }
                run.halt(End::Person("You said none of these is the one"), cx);
                return None;
            }
            let Stage::Choosing { among, .. } = &stage else {
                return Some(stage);
            };
            let then = if let Command::Open { app, or } = &step.command {
                std::iter::once(app)
                    .chain(or)
                    .nth(index)
                    .cloned()
                    .map(After::Open)
            } else {
                among.get(index).cloned().map(After::Judge)
            };
            let Some(then) = then else { return Some(stage) };
            step.settled = true;
            cx.out.push(Effect::Guard);
            Some(Stage::Rearming(then))
        });
    }

    /// The person chose among the model's choices: their choice goes to the model as their words.
    fn model_answered(&mut self, question: QuestionId, index: usize, cx: &mut Cx<'_>) {
        let Some((asked, between)) = self.rounds.question.take() else {
            return;
        };
        if asked != question {
            self.rounds.question = Some((asked, between));
            return;
        }
        match (between, index) {
            // Words sent while the person speaks could reach the model in the middle of the speech.
            (Between::Choices(choices), _) if index < choices.len() => {
                match choices.into_iter().nth(index) {
                    Some(chosen) if self.phrase.is_some() => self.rounds.chosen = Some(chosen),
                    Some(chosen) => self.look(Some(chosen), cx),
                    None => {}
                }
            }
            (between, _) => self.rounds.question = Some((asked, between)),
        }
    }

    pub(crate) fn settle_unknown(
        &mut self,
        settled: StepId,
        answer: UnknownAnswer,
        cx: &mut Cx<'_>,
    ) {
        let unknown =
            matches!(&self.step, Some(Step { id, stage: Stage::Unknown, .. }) if *id == settled);
        if !unknown {
            return;
        }
        match answer {
            UnknownAnswer::Happened => {
                let paused = self.pause.is_some();
                self.carry_on(cx);
                if let Some(step) = self.step.take() {
                    self.done.push(step.describe());
                }
                self.unproven = Some(Unproven::Consequence(
                    "You said it happened; dove did not see it".to_owned(),
                ));
                if paused {
                    self.resume_in.clone_from(&self.front);
                }
                if paused && self.acting.on() {
                    // The pause turned takeover listening off; the next step waits for it, then reads the front app.
                    cx.out.push(Effect::Guard);
                } else {
                    self.begin(cx);
                }
            }
            UnknownAnswer::DidNotHappen => self.halt(End::Person("You said it did not happen"), cx),
            UnknownAnswer::StopRun => self.stopped(cx),
        }
    }

    /// After a pause, an expired approval is asked again; anything else waits for the takeover guard.
    pub(crate) fn go_on(&mut self, cx: &mut Cx<'_>) {
        let expired = matches!(
            &self.step,
            Some(Step {
                stage: Stage::Asking { expired: true, .. },
                ..
            })
        );
        if expired {
            self.with_step(cx, |run, step, stage, cx| {
                let Stage::Asking { pick, risk, .. } = stage else {
                    return Some(stage);
                };
                run.ask(step, risk, pick, cx)
            });
        } else if self.acting.on() {
            self.rearm_after_pause(cx);
        } else {
            self.begin(cx);
        }
    }

    /// Settling a card while paused is taken as Carry on.
    fn carry_on(&mut self, cx: &mut Cx<'_>) {
        if let Some((_, since)) = self.pause.take() {
            self.unpaused(since, cx.now.at);
            cx.emit(RunEvent::Resumed { run: self.id });
        }
    }

    /// An open card stays as it is; anything else waits for takeover listening and the front app again.
    fn rearm_after_pause(&mut self, cx: &mut Cx<'_>) {
        let card = matches!(
            &self.step,
            Some(Step {
                stage: Stage::Asking { .. } | Stage::Choosing { .. } | Stage::Unknown,
                ..
            })
        );
        if card {
            return;
        }
        self.with_step(cx, |_, _, stage, _| {
            Some(Stage::Rearming(After::Continue(Box::new(stage))))
        });
        cx.out.push(Effect::Guard);
    }

    /// The takeover guard is on again: go on with what waited for it.
    pub(crate) fn rearmed(&mut self, cx: &mut Cx<'_>) {
        if self.step.is_none() {
            return self.begin(cx);
        }
        self.with_step(cx, |_, _, stage, cx| {
            let Stage::Rearming(then) = stage else {
                return Some(stage);
            };
            cx.out.push(Effect::ReadFront);
            Some(Stage::Checking(then))
        });
    }

    pub(crate) fn expire(&mut self, approval: ApprovalId, cx: &mut Cx<'_>) {
        cx.emit(RunEvent::ApprovalSettled {
            run: self.id,
            approval,
            settlement: Settlement::Expired,
        });
        self.pause_for(dove_contract::run::PauseReason::ApprovalExpired {}, cx);
    }
}
