use dove_contract::run::{Failure, RunEvent, TranscriptStage};
use dove_contract::value::App;

use crate::command::{Command, Parsed, fold, parse};
use crate::ports::{Heard, ReadError, Seen, SpeechError};
use crate::run::engine::{Cx, Effect, FINAL_LIMIT, Outcome, Run, Speech, short};
use crate::run::halt::{End, Miss, Unheard};
use crate::run::think::{Mind, Phrase, Thinking};

impl Run {
    pub(crate) fn end_speech(&mut self, keep: bool, cx: &mut Cx<'_>) {
        if self.speech != Speech::Open {
            return;
        }
        if self.voice {
            return self.voice_ended(keep, cx);
        }
        if keep {
            cx.out.push(Effect::FinishListening);
            self.speech = Speech::Ending {
                by: cx.now.at + FINAL_LIMIT,
            };
        } else {
            self.stopped(cx);
        }
    }

    pub(crate) fn heard(&mut self, heard: Heard, heard_before: &mut bool, cx: &mut Cx<'_>) {
        // shortcut: the spoken transcript and the model's own history keep a dictated password; upgrade with the vault adapter.
        if self.speech == Speech::Closed {
            return;
        }
        match heard {
            Heard::Partial(words) if !words.trim().is_empty() => {
                *heard_before = true;
                cx.emit(RunEvent::Transcript {
                    run: self.id,
                    text: words.clone(),
                    stage: TranscriptStage::Partial,
                });
                self.partial = Some(words);
            }
            Heard::Partial(_) => {}
            Heard::Final(words) if words.trim().is_empty() => {
                self.speech = Speech::Closed;
                self.halt(
                    End::Unheard(Unheard::Speech(Failure::NothingHeard {
                        heard_words_before: *heard_before,
                    })),
                    cx,
                );
            }
            Heard::Final(words) => {
                *heard_before = true;
                self.speech = Speech::Closed;
                cx.emit(RunEvent::Transcript {
                    run: self.id,
                    text: words.clone(),
                    stage: TranscriptStage::Final,
                });
                self.sentence = Some(words);
                self.read_sentence(cx);
            }
            Heard::Failed(error) => {
                self.speech = Speech::Closed;
                self.speech_failed(error, *heard_before, cx);
            }
        }
    }

    /// The final words never came in time.
    pub(crate) fn final_overdue(&mut self, heard_before: bool, cx: &mut Cx<'_>) {
        cx.out.push(Effect::CancelListening);
        self.speech = Speech::Closed;
        self.speech_failed(SpeechError::Interrupted, heard_before, cx);
    }

    fn speech_failed(&mut self, error: SpeechError, heard_before: bool, cx: &mut Cx<'_>) {
        let failure = match error {
            SpeechError::NotAllowed(permission) => Failure::PermissionMissing { permission },
            SpeechError::NothingHeard => Failure::NothingHeard {
                heard_words_before: heard_before,
            },
            SpeechError::Interrupted => match self.partial.as_deref() {
                Some(partial) => Failure::SpeechNotUnderstood {
                    heard: short(partial),
                },
                None => Failure::NothingHeard {
                    heard_words_before: heard_before,
                },
            },
            SpeechError::NoModel => Failure::SpeechModelMissing {},
            SpeechError::Unavailable => Failure::SpeechUnavailable {},
            SpeechError::TurnedOff => Failure::SpeechTurnedOff {},
        };
        self.halt(End::Unheard(Unheard::Speech(failure)), cx);
    }

    /// Reads before the words are final: the installed apps, then the front app and its menus. Nothing acts.
    pub(crate) fn reading(&mut self, outcome: Outcome, cx: &mut Cx<'_>) -> Option<Outcome> {
        match outcome {
            Outcome::ModelOpen { open, sound } => self.model_opened(open, sound, cx),
            Outcome::Hearing(heard) => self.hearing(heard, cx),
            Outcome::Installed(apps) => self.got_installed(apps, cx),
            Outcome::Listening(Ok(())) => {
                cx.emit(RunEvent::Listening { run: self.id });
                cx.out.push(Effect::ReadFront);
            }
            Outcome::Listening(Err(error)) => {
                self.speech = Speech::Closed;
                self.speech_failed(error, false, cx);
            }
            Outcome::Front(front) if self.reading => {
                self.front = front;
                self.read_menus(cx);
            }
            Outcome::Prepared(prepared) if self.looking() => {
                if self.paged(prepared, cx).is_some() {
                    self.read_window(cx);
                }
            }
            Outcome::Menus(menus) if self.reading => self.got_menus(menus, cx),
            other @ (Outcome::LookedAgain(_)
            | Outcome::Prepared(_)
            | Outcome::Front(_)
            | Outcome::Menus(_)
            | Outcome::Visible(_)
            | Outcome::Focused(_)
            | Outcome::Text(_)
            | Outcome::Selected(_)
            | Outcome::Shown(_)
            | Outcome::Watching(_)
            | Outcome::Acted(_)
            | Outcome::Opened(_)
            | Outcome::Searched(_)
            | Outcome::Guarding(_)) => return Some(other),
        }
        None
    }

    /// Listening starts with the installed app names as likely words; a typed request reads the front app.
    fn got_installed(&mut self, apps: Vec<App>, cx: &mut Cx<'_>) {
        self.installed = apps;
        if self.speech == Speech::Open && !self.voice {
            let likely = self
                .installed
                .iter()
                .map(|app| app.name.as_str().to_owned())
                .collect();
            cx.out.push(Effect::Listen(likely));
        } else {
            cx.out.push(Effect::ReadFront);
        }
    }

    fn got_menus(&mut self, menus: Result<Seen, ReadError>, cx: &mut Cx<'_>) {
        if let Err(ReadError::NotAllowed(permission)) = menus {
            self.menus_denied = Some(permission);
        }
        (self.menu_items, self.menus_whole) =
            menus.map_or((Vec::new(), false), |seen| (seen.elements, seen.whole));
        self.menus = self
            .menu_items
            .iter()
            .filter_map(|element| element.target.label.clone())
            .collect();
        self.read(cx);
    }

    fn read_menus(&mut self, cx: &mut Cx<'_>) {
        match self.touchable_front(cx) {
            Some(app) => cx.out.push(Effect::ReadMenus(app)),
            None => self.read(cx),
        }
    }

    /// Another app came to the front while its page was awaited: the look starts over in it.
    pub(crate) fn look_again(&mut self, cx: &mut Cx<'_>) {
        self.reading = true;
        self.read_menus(cx);
    }

    /// A prepare asked for the model's list, not for a step.
    pub(crate) fn looking(&self) -> bool {
        self.relist
            || matches!(
                self.thinking,
                Some(Thinking::Reading(_) | Thinking::Looking(_))
            )
    }

    fn read(&mut self, cx: &mut Cx<'_>) {
        self.reading = false;
        if matches!(
            self.thinking,
            Some(Thinking::Looking(_) | Thinking::Reading(_))
        ) || self.voice
        {
            return self.read_window(cx);
        }
        self.read_sentence(cx);
    }

    /// The one way the model's list is read, after the front app and its menus: an app never touched
    /// is not read; any other is prepared once in the run, then its window is read. While the person
    /// speaks, the window is read at once and the app is prepared after the screen goes out.
    pub(crate) fn read_window(&mut self, cx: &mut Cx<'_>) {
        let peek = self.launching(cx) && matches!(self.thinking, Some(Thinking::Looking(None)));
        match self.touchable_front(cx) {
            Some(front)
                if !self.prepared.contains(&front.id)
                    && !peek
                    && self.phrase != Some(Phrase::Listing) =>
            {
                self.ask_page(front, cx);
            }
            Some(front) => cx.out.push(Effect::ReadVisible(front)),
            None => self.seen_for_model(
                Ok(Seen {
                    elements: Vec::new(),
                    whole: true,
                    lists: Vec::new(),
                }),
                cx,
            ),
        }
    }

    /// The one place a sentence becomes commands; a typed request comes here too, with no transcript.
    pub(crate) fn read_sentence(&mut self, cx: &mut Cx<'_>) {
        if self.reading {
            return;
        }
        let Some(sentence) = self.sentence.take() else {
            return;
        };
        match parse(&sentence, &self.installed, &self.menus) {
            // A menu item after an open was not checked against any menu: the model reads that sentence.
            Parsed::Commands(commands) if self.mind != Mind::Absent && self.guessed(&commands) => {
                self.think(sentence, cx);
            }
            Parsed::Commands(commands) => self.run_plan(commands, cx),
            Parsed::NotFound(_) if !self.looked_again => {
                self.looked_again = true;
                self.sentence = Some(sentence);
                cx.out.push(Effect::LookAgain);
            }
            // With a model, anything that is not a whole chain of known commands goes to it.
            Parsed::NotFound(_) | Parsed::NotACommand if self.mind != Mind::Absent => {
                self.think(sentence, cx);
            }
            Parsed::NotFound(name) => {
                self.halt(Miss::NotInstalled(name), cx);
            }
            Parsed::NotACommand if let Some(permission) = self.menus_denied => {
                self.halt(End::Permission(permission), cx);
            }
            Parsed::NotACommand => self.halt(
                End::Unheard(Unheard::Speech(Failure::SpeechNotUnderstood {
                    heard: short(&sentence),
                })),
                cx,
            ),
        }
    }

    fn guessed(&self, commands: &[Command]) -> bool {
        commands.iter().any(|command| {
            matches!(command, Command::Menu(label)
                if !self.menus.iter().any(|menu| fold(menu) == label.as_str()))
        })
    }
}
