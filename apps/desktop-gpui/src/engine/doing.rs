use dove_contract::run::{RunEvent, TranscriptStage};
use dove_contract::value::ApprovalId;

/// What dove is doing, as the island and the menu bar show it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Doing {
    #[default]
    Ready,
    Listening,
    Working,
    Waiting,
    /// An approval or a question waits for the person.
    Asking,
    Paused,
}

impl Doing {
    /// What dove is doing once this event is heard.
    pub const fn after(event: &RunEvent) -> Self {
        match event {
            RunEvent::Listening { .. }
            | RunEvent::Transcript {
                stage: TranscriptStage::Partial,
                ..
            } => Self::Listening,
            RunEvent::Started { .. }
            | RunEvent::GettingReady { .. }
            | RunEvent::Transcript {
                stage: TranscriptStage::Final,
                ..
            }
            | RunEvent::StepStarted { .. }
            | RunEvent::StepFinished { .. }
            | RunEvent::StepRetried { .. }
            | RunEvent::ApprovalSettled { .. }
            | RunEvent::CourseChanged { .. }
            | RunEvent::Annotation { .. }
            | RunEvent::Resumed { .. } => Self::Working,
            RunEvent::WaitingForModel { .. } => Self::Waiting,
            RunEvent::ResultUnknown { .. }
            | RunEvent::ApprovalNeeded { .. }
            | RunEvent::ApprovalTimed { .. }
            | RunEvent::QuestionAsked { .. } => Self::Asking,
            RunEvent::Paused { .. } => Self::Paused,
            RunEvent::Finished { .. } | RunEvent::Stopped { .. } | RunEvent::Failed { .. } => {
                Self::Ready
            }
        }
    }
}

/// The run as the person sees it: the approvals and the question still open, and what it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    approvals: Vec<ApprovalId>,
    question: bool,
    shown: Doing,
}

impl Status {
    /// What is shown after this event, only when it changed. An open ask outlasts the working and
    /// waiting events that come while it waits.
    pub fn hear(&mut self, event: &RunEvent) -> Option<Doing> {
        match event {
            RunEvent::ApprovalNeeded { approval, .. } => {
                if !self.approvals.contains(&approval.id) {
                    self.approvals.push(approval.id);
                }
            }
            RunEvent::ApprovalSettled { approval, .. } => {
                self.approvals.retain(|id| id != approval);
            }
            RunEvent::QuestionAsked { .. } => self.question = true,
            RunEvent::WaitingForModel { .. } | RunEvent::StepStarted { .. } => {
                self.question = false;
            }
            RunEvent::Started { .. }
            | RunEvent::Finished { .. }
            | RunEvent::Stopped { .. }
            | RunEvent::Failed { .. } => {
                self.approvals.clear();
                self.question = false;
            }
            RunEvent::Listening { .. }
            | RunEvent::GettingReady { .. }
            | RunEvent::Transcript { .. }
            | RunEvent::StepFinished { .. }
            | RunEvent::StepRetried { .. }
            | RunEvent::ResultUnknown { .. }
            | RunEvent::CourseChanged { .. }
            | RunEvent::Annotation { .. }
            | RunEvent::Paused { .. }
            | RunEvent::Resumed { .. }
            | RunEvent::ApprovalTimed { .. } => {}
        }
        let open = !self.approvals.is_empty() || self.question;
        let doing = Doing::after(event);
        let now = if open && (doing == Doing::Working || doing == Doing::Waiting) {
            Doing::Asking
        } else {
            doing
        };
        (now != self.shown).then(|| {
            self.shown = now;
            now
        })
    }

    pub const fn shown(&self) -> Doing {
        self.shown
    }
}
