//! The decider with an in-memory connection in place of the network. The answers are written after
//! the reference's example.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use dove_contract::value::ApiKey;
use dove_models::openai::{
    Answer, Answers, Choice, Choices, Connect, Decider, Fault, Input, Kind, Level, Levels,
    Malformed, Operation, Piece, Pipe, Probability, Question, Questions, Retry, Value,
};
use dove_runtime::decide::{self as neutral, About, Undecided};
use serde_json::{Value as Json, json};

const MADE_UP_KEY: &str = "made-up-key-0123456789";

enum Turn {
    Answer(String),
    /// The server had closed the connection: nothing comes back.
    Closed,
}

#[derive(Default)]
struct Server {
    turns: VecDeque<Turn>,
    connections: u32,
    requests: Vec<Vec<u8>>,
}

type Shared = Arc<Mutex<Server>>;

fn lock(server: &Shared) -> MutexGuard<'_, Server> {
    server.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One connection: what is written is one request per flush, and each request gets the next turn,
/// read back a few bytes at a time.
struct Fake {
    server: Shared,
    writing: Vec<u8>,
    reading: VecDeque<u8>,
    closed: bool,
}

impl Write for Fake {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.writing.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut server = lock(&self.server);
        server.requests.push(std::mem::take(&mut self.writing));
        match server.turns.pop_front() {
            Some(Turn::Answer(text)) if !self.closed => self.reading.extend(text.into_bytes()),
            Some(Turn::Answer(_) | Turn::Closed) | None => self.closed = true,
        }
        Ok(())
    }
}

impl Read for Fake {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let mut read = 0;
        for slot in bytes.iter_mut().take(7) {
            let Some(byte) = self.reading.pop_front() else {
                break;
            };
            *slot = byte;
            read += 1;
        }
        Ok(read)
    }
}

impl Pipe for Fake {
    fn wait(&mut self, _wait: Duration) -> io::Result<()> {
        Ok(())
    }
}

fn connect(server: &Shared) -> Box<Connect> {
    let server = Arc::clone(server);
    Box::new(move |_within| {
        lock(&server).connections += 1;
        let fake = Fake {
            server: Arc::clone(&server),
            writing: Vec::new(),
            reading: VecDeque::new(),
            closed: false,
        };
        Ok(Box::new(fake) as Box<dyn Pipe>)
    })
}

fn decider(server: &Shared) -> Result<Decider> {
    let key = ApiKey::try_from(MADE_UP_KEY.to_owned())?;
    Ok(Decider::with_connect(
        key,
        "made-up-decider",
        connect(server),
    ))
}

fn answered(status: &str, extra: &str, body: &Json) -> Turn {
    let body = body.to_string();
    Turn::Answer(format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\n\r\n{body}",
        body.len()
    ))
}

fn chunked(body: &Json) -> Turn {
    let body = body.to_string();
    let (first, second) = body.split_at(body.len() / 2);
    Turn::Answer(format!(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x};part=1\r\n{first}\r\n{:x}\r\n{second}\r\n0\r\n\r\n",
        first.len(),
        second.len()
    ))
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

fn questions() -> Result<Questions> {
    let choices = Choices::try_from(vec![
        Choice {
            value: text("billing"),
            description: Some("Money owed or paid".into()),
        },
        Choice {
            value: text("other"),
            description: None,
        },
    ])?;
    let levels = Levels::try_from(vec![
        Level {
            label: "Cosmetic".into(),
            description: None,
        },
        Level {
            label: "Blocked".into(),
            description: Some("Nothing works".into()),
        },
    ])?;
    Ok(Questions::try_from(vec![
        Question::Predicate {
            instructions: "Is a dialog open?".into(),
        },
        Question::Choice {
            instructions: "Which department?".into(),
            choices,
        },
        Question::Score {
            instructions: "How severe?".into(),
            levels,
        },
        Question::Predicate {
            instructions: "Is it safe?".into(),
        },
    ])?)
}

fn input() -> Result<Input> {
    Ok(Input::try_from(vec![
        Piece::Text("The invoice page".into()),
        Piece::Json(json!({ "open": ["Save", "Cancel"] })),
    ])?)
}

fn decided() -> Json {
    json!({
        "model": "made-up-decider",
        "answers": [
            { "type": "predicate", "name": null, "probability": 0.92 },
            { "type": "choice", "name": null, "choice": "billing", "confidence": 0.93,
              "probabilities": [{ "value": "billing", "probability": 0.95 }, { "value": "other", "probability": 0.02 }] },
            { "type": "score", "name": null, "score": 0.7, "confidence": 0.55,
              "probabilities": [{ "value": 0, "label": "Cosmetic", "probability": 0.3 }, { "value": 1, "label": "Blocked", "probability": 0.7 }] },
            { "type": "refusal", "name": null }
        ],
        "usage": { "input_tokens": 2000, "input_tokens_details": { "cached_tokens": 1000, "cache_write_tokens": 0 },
                   "output_tokens": 4, "output_tokens_details": { "reasoning_tokens": 0 }, "total_tokens": 2004 }
    })
}

fn chance(value: f64) -> Result<Probability> {
    Probability::try_from(value).map_err(anyhow::Error::msg)
}

fn run<T>(test: impl Future<Output = T>) -> Result<T> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .build()?
        .block_on(test))
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn ask(decider: &Decider) -> Result<Result<Answers, Fault>> {
    let (input, questions) = (input()?, questions()?);
    run(decider.ask(&input, &questions, soon()))
}

#[test]
fn typed_questions_are_answered_with_probabilities_and_their_cost() -> Result<()> {
    let server = Shared::default();
    lock(&server).turns = VecDeque::from([chunked(&decided())]);
    let decider = decider(&server)?;
    let Ok(answers) = ask(&decider)? else {
        bail!("no answers");
    };
    let expected = vec![
        Answer::Predicate {
            probability: chance(0.92)?,
        },
        Answer::Choice {
            choice: text("billing"),
            confidence: chance(0.93)?,
            probabilities: vec![
                (text("billing"), chance(0.95)?),
                (text("other"), chance(0.02)?),
            ],
        },
        Answer::Score {
            score: 0.7,
            confidence: chance(0.55)?,
            probabilities: vec![(0, chance(0.3)?), (1, chance(0.7)?)],
        },
        Answer::Refusal,
    ];
    assert_eq!(answers.answers, expected);
    // 1,000 tokens at 0.10 and 1,000 cached at 0.01 per million: 110 millionths of a dollar.
    assert_eq!(
        (answers.cost.micros(), decider.spent().micros()),
        (110, 110)
    );
    Ok(())
}

#[test]
fn the_request_names_the_model_the_key_and_each_question() -> Result<()> {
    let server = Shared::default();
    lock(&server).turns = VecDeque::from([chunked(&decided())]);
    assert!(ask(&decider(&server)?)?.is_ok());
    let server = lock(&server);
    let Some(request) = server.requests.first() else {
        bail!("nothing sent");
    };
    let request = std::str::from_utf8(request)?;
    let Some((head, body)) = request.split_once("\r\n\r\n") else {
        bail!("no head");
    };
    assert!(head.starts_with("POST /v1/decisions HTTP/1.1\r\nHost: api.openai.com\r\n"));
    assert!(head.contains(&format!("\r\nAuthorization: Bearer {MADE_UP_KEY}\r\n")));
    assert!(head.contains(&format!("\r\nContent-Length: {}", body.len())));
    let body: Json = serde_json::from_str(body)?;
    assert_eq!(body["model"], json!("made-up-decider"));
    assert_eq!(
        body["input"][0]["content"][1],
        json!({ "type": "input_json", "data": { "open": ["Save", "Cancel"] } })
    );
    assert_eq!(
        body["questions"][1]["choices"][0],
        json!({ "value": "billing", "description": "Money owed or paid" })
    );
    assert_eq!(
        body["questions"][2]["levels"][0],
        json!({ "label": "Cosmetic" })
    );
    Ok(())
}

#[test]
fn one_connection_carries_call_after_call_until_the_server_closes_it() -> Result<()> {
    let server = Shared::default();
    lock(&server).turns = VecDeque::from([
        answered("200 OK", "", &decided()),
        answered("200 OK", "Connection: close\r\n", &decided()),
        chunked(&decided()),
    ]);
    let decider = decider(&server)?;
    for _ in 0..3 {
        assert!(ask(&decider)?.is_ok());
    }
    assert_eq!(lock(&server).connections, 2);
    assert_eq!(decider.spent().micros(), 330);
    Ok(())
}

#[test]
fn a_kept_connection_the_server_closed_is_replaced_once() -> Result<()> {
    let server = Shared::default();
    lock(&server).turns = VecDeque::from([
        answered("200 OK", "", &decided()),
        Turn::Closed,
        answered("200 OK", "", &decided()),
    ]);
    let decider = decider(&server)?;
    assert!(ask(&decider)?.is_ok());
    assert!(ask(&decider)?.is_ok());
    {
        let held = lock(&server);
        assert_eq!((held.connections, held.requests.len()), (2, 3));
    }

    lock(&server).turns = VecDeque::from([Turn::Closed, Turn::Closed]);
    let Err(fault) = ask(&decider)? else {
        bail!("answered from nothing");
    };
    assert_eq!(
        (fault.kind, fault.retry),
        (Kind::Unreachable, Retry::Permanent)
    );
    let held = lock(&server);
    assert_eq!((held.connections, held.requests.len()), (3, 5));
    Ok(())
}

#[test]
fn a_refusal_is_read_through_the_fault_table_without_its_message() -> Result<()> {
    let server = Shared::default();
    let error = json!({ "error": { "type": "rate_limit_error", "code": "rate_limit_exceeded", "message": "made-up secret words", "param": null } });
    lock(&server).turns = VecDeque::from([answered(
        "429 Too Many Requests",
        "Retry-After: 7\r\n",
        &error,
    )]);
    let decider = decider(&server)?;
    let Err(fault) = ask(&decider)? else {
        bail!("not refused");
    };
    assert_eq!(
        (fault.kind, fault.retry, fault.operation, fault.status),
        (
            Kind::RateLimited,
            Retry::Temporary,
            Operation::Decide,
            Some(429)
        )
    );
    assert_eq!(fault.retry_after, Some(Duration::from_secs(7)));
    assert!(!format!("{fault:?} {fault}").contains("made-up secret words"));
    assert_eq!(decider.spent().micros(), 0);
    Ok(())
}

#[test]
fn answers_that_do_not_fit_their_questions_are_refused() -> Result<()> {
    let mut wrong_count = decided();
    wrong_count["answers"].as_array_mut().map(Vec::pop);
    let mut wrong_kind = decided();
    wrong_kind["answers"][0] = json!({ "type": "score", "score": 1.0, "confidence": 0.5 });
    let mut not_offered = decided();
    not_offered["answers"][1]["choice"] = json!("shipping");
    let mut no_such_level = decided();
    no_such_level["answers"][2]["probabilities"][1]["value"] = json!(2);
    let mut too_likely = decided();
    too_likely["answers"][0]["probability"] = json!(1.5);
    for (name, body) in [
        ("count", wrong_count),
        ("kind", wrong_kind),
        ("choice", not_offered),
        ("level", no_such_level),
        ("probability", too_likely),
    ] {
        let server = Shared::default();
        lock(&server).turns = VecDeque::from([answered("200 OK", "", &body)]);
        let Err(fault) = ask(&decider(&server)?)? else {
            bail!("{name}: accepted");
        };
        assert_eq!(fault.kind, Kind::Unexpected, "{name}");
    }
    Ok(())
}

#[test]
fn a_call_whose_time_has_passed_is_not_made() -> Result<()> {
    let server = Shared::default();
    let decider = decider(&server)?;
    let (input, questions) = (input()?, questions()?);
    let Err(fault) = run(decider.ask(&input, &questions, Instant::now()))? else {
        bail!("answered");
    };
    assert_eq!(
        (fault.kind, fault.operation),
        (Kind::OutOfTime, Operation::Decide)
    );
    assert_eq!(lock(&server).connections, 0);
    Ok(())
}

#[test]
fn questions_and_inputs_outside_the_limits_are_refused() {
    let predicate = || Question::Predicate {
        instructions: "Is it?".into(),
    };
    let choice = |value: &str| Choice {
        value: text(value),
        description: None,
    };
    let level = || Level {
        label: "Some".into(),
        description: None,
    };
    assert!(matches!(
        Questions::try_from(Vec::new()),
        Err(Malformed::Questions { count: 0 })
    ));
    let many: Vec<_> = (0..401).map(|_| predicate()).collect();
    assert!(matches!(
        Questions::try_from(many),
        Err(Malformed::Questions { count: 401 })
    ));
    assert!(matches!(
        Choices::try_from(vec![choice("a")]),
        Err(Malformed::Choices { count: 1 })
    ));
    assert!(matches!(
        Choices::try_from(vec![choice("a"), choice("a")]),
        Err(Malformed::SameChoice)
    ));
    let flags = Choices::try_from(vec![
        Choice {
            value: Value::Flag(true),
            description: None,
        },
        Choice {
            value: text("true"),
            description: None,
        },
    ]);
    assert!(flags.is_ok());
    let eleven: Vec<_> = (0..11).map(|_| level()).collect();
    assert!(matches!(
        Levels::try_from(eleven),
        Err(Malformed::Levels { count: 11 })
    ));
    assert!(matches!(
        Input::try_from(Vec::new()),
        Err(Malformed::Pieces { count: 0 })
    ));
    assert!(Probability::try_from(-0.1).is_err());
}

fn neutral_questions() -> Result<neutral::Questions> {
    Ok(neutral::Questions::try_from(vec![
        neutral::Question::YesNo {
            ask: "Is the request whole?".into(),
        },
        neutral::Question::Choice {
            ask: "What do the new words mean?".into(),
            choices: neutral::Choices::try_from(vec!["go on".into(), "stop".into()])?,
        },
        neutral::Question::Score {
            ask: "How sure is the person?".into(),
            levels: neutral::Levels::try_from(vec!["unsure".into(), "sure".into()])?,
        },
        neutral::Question::YesNo {
            ask: "Is it safe?".into(),
        },
    ])?)
}

fn neutral_answers() -> Json {
    json!({
        "answers": [
            { "type": "predicate", "probability": 0.92 },
            { "type": "choice", "choice": "stop", "confidence": 0.9,
              "probabilities": [{ "value": "stop", "probability": 0.9 }] },
            { "type": "score", "score": 0.7, "confidence": 0.55 },
            { "type": "refusal" }
        ]
    })
}

fn decide_through_the_port(
    decider: &Decider,
    by: Instant,
) -> Result<Result<Vec<neutral::Answer>, Undecided>> {
    let about = About::from("Words said so far: send the draft".to_owned());
    let questions = neutral_questions()?;
    run(neutral::Decider::decide(decider, &about, &questions, by))
}

fn sent_body(server: &Shared) -> Result<Json> {
    let server = lock(server);
    let Some(request) = server.requests.first() else {
        bail!("nothing sent");
    };
    let request = std::str::from_utf8(request)?;
    let Some((_, body)) = request.split_once("\r\n\r\n") else {
        bail!("no head");
    };
    Ok(serde_json::from_str(body)?)
}

#[test]
fn the_neutral_port_sends_its_questions_and_reads_each_answer_against_its_own() -> Result<()> {
    let server = Shared::default();
    lock(&server).turns = VecDeque::from([answered("200 OK", "", &neutral_answers())]);
    let answers = decide_through_the_port(&decider(&server)?, soon())?;
    let chance = |value| neutral::Probability::try_from(value);
    assert_eq!(
        answers,
        Ok(vec![
            neutral::Answer::YesNo { yes: chance(0.92)? },
            neutral::Answer::Choice {
                chosen: 1,
                confidence: chance(0.9)?,
            },
            neutral::Answer::Score {
                score: 0.7,
                confidence: chance(0.55)?,
            },
            neutral::Answer::Declined,
        ])
    );

    let body = sent_body(&server)?;
    assert_eq!(
        body["input"][0]["content"][0],
        json!({ "type": "input_text", "text": "Words said so far: send the draft" })
    );
    let kinds: Vec<&Json> = (0..4).map(|at| &body["questions"][at]["type"]).collect();
    assert_eq!(
        kinds,
        [
            &json!("predicate"),
            &json!("choice"),
            &json!("score"),
            &json!("predicate")
        ]
    );
    assert_eq!(
        body["questions"][1]["choices"],
        json!([{ "value": "go on" }, { "value": "stop" }])
    );
    assert_eq!(
        body["questions"][2]["levels"],
        json!([{ "label": "unsure" }, { "label": "sure" }])
    );
    Ok(())
}

#[test]
fn faults_reach_the_port_as_late_failed_or_unreadable() -> Result<()> {
    let late = decide_through_the_port(&decider(&Shared::default())?, Instant::now())?;
    assert_eq!(late, Err(Undecided::Late));

    let server = Shared::default();
    let error = json!({ "error": { "type": "rate_limit_error", "code": "rate_limit_exceeded", "message": "busy", "param": null } });
    lock(&server).turns = VecDeque::from([answered("429 Too Many Requests", "", &error)]);
    let refused = decide_through_the_port(&decider(&server)?, soon())?;
    assert_eq!(refused, Err(Undecided::Failed));

    let mut flag = neutral_answers();
    flag["answers"][1]["choice"] = json!(true);
    let mut unknown = neutral_answers();
    unknown["answers"][1]["choice"] = json!("later");
    unknown["answers"][1]["probabilities"] = json!([]);
    for (name, body) in [("flag", flag), ("unknown", unknown)] {
        let server = Shared::default();
        lock(&server).turns = VecDeque::from([answered("200 OK", "", &body)]);
        let read = decide_through_the_port(&decider(&server)?, soon())?;
        assert_eq!(read, Err(Undecided::Unreadable), "{name}");
    }
    Ok(())
}
