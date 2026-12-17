//! Responses folded from server messages written after the API reference's examples.

use anyhow::{Result, bail};
use dove_contract::live::{Arguments, CallId, ToolCall, ToolName};
use dove_models::openai::{Asked, Cut, Ended, Flaw, Fold, How, Kind, Retry, Served, Step, read};
use dove_runtime::board::Thought;
use serde_json::json;

use crate::wire::id;

fn fold(fold: &mut Fold, messages: &[String]) -> Result<Vec<Step>> {
    let mut steps = Vec::new();
    for message in messages {
        steps.extend(fold.take(read(message)?));
    }
    Ok(steps)
}

pub fn call(call_id: &str, name: &str, arguments: &str) -> String {
    json!({ "type": "response.output_item.done", "output_index": 0, "item": {
        "type": "function_call", "id": "fc_1", "call_id": call_id, "name": name, "arguments": arguments, "status": "completed",
    }})
    .to_string()
}

pub fn said(text: &str) -> String {
    json!({ "type": "response.output_item.done", "item": {
        "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": text }],
    }})
    .to_string()
}

/// An error event that turned a request away before it started, as the reference shows one.
pub fn turned_away(status: u16, code: &str, retry_after: Option<&str>) -> String {
    let kind = match status {
        429 => "rate_limit_error",
        503 => "service_unavailable_error",
        400..=499 => "invalid_request_error",
        _ => "server_error",
    };
    let mut error = json!({ "type": kind, "code": code, "message": "made-up", "param": null });
    if let Some(seconds) = retry_after {
        error["headers"] = json!({ "retry-after": seconds });
    }
    json!({ "type": "error", "status": status, "error": error }).to_string()
}

pub fn completed(response: &str) -> String {
    json!({ "type": "response.completed", "response": {
        "id": response, "status": "completed", "service_tier": "default",
        "usage": { "input_tokens": 10, "output_tokens": 2, "total_tokens": 12 },
    }})
    .to_string()
}

#[test]
fn a_call_is_thought_the_moment_its_item_is_done() -> Result<()> {
    let messages = [
        json!({ "type": "response.created", "response": { "id": "resp_1", "status": "in_progress" } }).to_string(),
        json!({ "type": "response.output_item.added", "item": { "type": "function_call", "call_id": "call_1", "name": "press", "arguments": "" } }).to_string(),
        json!({ "type": "response.function_call_arguments.delta", "item_id": "fc_1", "delta": "{" }).to_string(),
        call("call_1", "press", r#"{"element":4}"#),
    ];
    let mut folding = Fold::default();
    let expected = ToolCall {
        id: CallId::try_from("call_1")?,
        tool: ToolName::try_from("press")?,
        arguments: Arguments::try_from(r#"{"element":4}"#)?,
    };
    assert_eq!(
        fold(&mut folding, &messages)?,
        vec![Step::Think(Thought::Call(expected))]
    );
    let Some(Step::Ended(ended)) = folding.take(read(&completed("resp_1"))?) else {
        bail!("not ended");
    };
    assert_eq!(ended.previous.response, id("resp_1")?);
    assert_eq!(
        ended.previous.calls,
        vec![Asked {
            call_id: "call_1".into(),
            flaw: None
        }]
    );
    assert_eq!(ended.how, How::Completed);
    assert_eq!(ended.served, Some(Served::Standard));
    assert_eq!(ended.usage.map(|u| u.input_tokens), Some(10));
    Ok(())
}

#[test]
fn a_call_the_contract_refuses_is_kept_to_answer_and_never_thought() -> Result<()> {
    let messages = [
        call("call 1", "press", "{}"),
        call("call_2", "Press", "{}"),
        call("call_3", "press", "[1]"),
        completed("resp_2"),
    ];
    let steps = fold(&mut Fold::default(), &messages)?;
    let [
        Step::Refused(Flaw::CallId),
        Step::Refused(Flaw::ToolName),
        Step::Refused(Flaw::Arguments),
        Step::Ended(Ended { previous, .. }),
    ] = steps.as_slice()
    else {
        bail!("not three refusals and an end: {steps:?}");
    };
    let flaws: Vec<(&str, Option<Flaw>)> = previous
        .calls
        .iter()
        .map(|asked| (&*asked.call_id, asked.flaw))
        .collect();
    assert_eq!(
        flaws,
        vec![
            ("call 1", Some(Flaw::CallId)),
            ("call_2", Some(Flaw::ToolName)),
            ("call_3", Some(Flaw::Arguments)),
        ]
    );
    Ok(())
}

#[test]
fn words_are_said_once_their_message_is_whole() -> Result<()> {
    let messages = [
        json!({ "type": "response.output_text.delta", "item_id": "msg_1", "delta": "Open" })
            .to_string(),
        said("Opening the list."),
        said("  "),
    ];
    assert_eq!(
        fold(&mut Fold::default(), &messages)?,
        vec![Step::Think(Thought::Said("Opening the list.".into()))]
    );
    Ok(())
}

#[test]
fn a_response_cut_short_says_why() -> Result<()> {
    let steered = json!({ "type": "response.incomplete", "response": { "id": "resp_3", "incomplete_details": { "reason": "steered" } } });
    let silent = json!({ "type": "response.incomplete", "response": { "id": "resp_4" } });
    let new = json!({ "type": "response.incomplete", "response": { "id": "resp_5", "incomplete_details": { "reason": "made_up" } } });
    let mut folding = Fold::default();
    let hows: Vec<Option<How>> = [steered, silent, new]
        .iter()
        .map(|message| match folding.take(read(&message.to_string())?) {
            Some(Step::Ended(ended)) => Ok(Some(ended.how)),
            _ => Ok(None),
        })
        .collect::<Result<_>>()?;
    assert_eq!(
        hows,
        vec![
            Some(How::Cut(Some(Cut::Steered))),
            Some(How::Cut(None)),
            Some(How::Cut(Some(Cut::Other("made_up".into())))),
        ]
    );
    Ok(())
}

#[test]
fn a_failed_response_is_never_tried_again_on_its_own() -> Result<()> {
    let failed = json!({ "type": "response.failed", "response": { "id": "resp_6", "status": "failed",
        "error": { "code": "rate_limit_exceeded", "message": "made-up" }, "usage": null } });
    let Some(Step::Failed { fault, usage }) = Fold::default().take(read(&failed.to_string())?)
    else {
        bail!("not failed");
    };
    assert_eq!(
        (fault.kind, fault.retry, fault.code.as_deref()),
        (
            Kind::RateLimited,
            Retry::Permanent,
            Some("rate_limit_exceeded")
        )
    );
    assert_eq!(usage, None);
    Ok(())
}

#[test]
fn a_refused_request_ends_the_response_with_its_fault() -> Result<()> {
    let error = r#"{"type":"error","status":400,"error":{"type":"invalid_request_error","code":"previous_response_not_found","message":"made-up","param":"previous_response_id"}}"#;
    let Some(Step::Failed { fault, .. }) = Fold::default().take(read(error)?) else {
        bail!("not failed");
    };
    assert_eq!((fault.kind, fault.retry), (Kind::Expired, Retry::Temporary));
    Ok(())
}

#[test]
fn steering_and_unknown_events_pass_by_and_each_response_starts_empty() -> Result<()> {
    let mut folding = Fold::default();
    let quiet = [
        r#"{"type":"response.steer.accepted","steer":{"id":"s"}}"#,
        r#"{"type":"response.steer.pending","required_input":[]}"#,
        r#"{"type":"response.steer.failed","error":{"type":"invalid_request_error","code":"response_not_active","message":"m"}}"#,
        r#"{"type":"rate_limits.updated"}"#,
    ];
    for message in quiet {
        assert_eq!(folding.take(read(message)?), None, "{message}");
    }
    let first = fold(
        &mut folding,
        &[call("call_1", "press", "{}"), completed("resp_8")],
    )?;
    assert_eq!(first.len(), 2);
    let Some(Step::Ended(second)) = folding.take(read(&completed("resp_9"))?) else {
        bail!("not ended");
    };
    assert!(second.previous.calls.is_empty());
    Ok(())
}
