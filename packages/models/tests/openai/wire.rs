//! Messages written from the API reference's examples, not recorded from the provider.

use std::time::Duration;

use anyhow::{Result, bail};
use dove_contract::live::ToolName;
use dove_models::openai::{
    ApiError, Create, Cut, Detail, Effort, Event, FunctionTool, Garbled, Item, MOST_RETRY_AFTER,
    Output, Part, ResponseId, Served, Settings, Speaker, Tier, read, refusal, steer,
};
use serde_json::{Value, json};

pub fn settings(tools: Vec<FunctionTool>) -> Settings {
    Settings {
        model: "made-up-model".into(),
        instructions: "Act on the screen.".into(),
        tools,
        effort: Effort::Low,
        tier: Tier::Fast,
        parallel_calls: true,
        detail: Detail::Original,
    }
}

pub fn press() -> Result<FunctionTool> {
    let parameters = json!({
        "type": "object",
        "properties": { "element": { "type": "integer" } },
        "required": ["element"],
        "additionalProperties": false,
    });
    Ok(FunctionTool::new(
        ToolName::try_from("press")?,
        "Press one element.",
        parameters,
    )?)
}

pub fn id(text: &str) -> Result<ResponseId> {
    Ok(ResponseId::try_from(text.to_owned())?)
}

fn sent(text: &str) -> Result<Value> {
    Ok(serde_json::from_str(text)?)
}

#[test]
fn a_request_is_written_whole_and_never_stored() -> Result<()> {
    let settings = settings(vec![press()?]);
    let previous = id("resp_abc")?;
    let input = vec![
        Item::FunctionCallOutput {
            call_id: "call_123",
            output: r#"{"done":true}"#.to_owned(),
        },
        Item::Message {
            role: Speaker::User,
            content: vec![Part::InputText {
                text: "Now optimize it.".to_owned(),
            }],
        },
    ];
    let text = Create::new(&settings, Some(&previous), input).to_text()?;
    let expected = json!({
        "type": "response.create",
        "model": "made-up-model",
        "instructions": "Act on the screen.",
        "input": [
            { "type": "function_call_output", "call_id": "call_123", "output": "{\"done\":true}" },
            { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "Now optimize it." }] },
        ],
        "previous_response_id": "resp_abc",
        "tools": [{
            "type": "function",
            "name": "press",
            "description": "Press one element.",
            "strict": true,
            "parameters": {
                "type": "object",
                "properties": { "element": { "type": "integer" } },
                "required": ["element"],
                "additionalProperties": false,
            },
        }],
        "parallel_tool_calls": true,
        "reasoning": { "effort": "low" },
        "service_tier": "fast",
        "store": false,
    });
    assert_eq!(sent(&text)?, expected);
    Ok(())
}

#[test]
fn a_warm_up_prepares_the_same_prefix_with_no_answer() -> Result<()> {
    let settings = Settings {
        effort: Effort::XHigh,
        tier: Tier::Default,
        parallel_calls: false,
        ..settings(Vec::new())
    };
    let message = sent(&Create::warm_up(&settings).to_text()?)?;
    assert_eq!(message["generate"], json!(false));
    assert_eq!(message["store"], json!(false));
    assert_eq!(message["input"], json!([]));
    assert_eq!(message["reasoning"], json!({ "effort": "xhigh" }));
    assert_eq!(message["service_tier"], json!("default"));
    assert_eq!(message["parallel_tool_calls"], json!(false));
    assert!(message.get("previous_response_id").is_none());
    Ok(())
}

#[test]
fn a_steer_carries_only_its_documented_fields() -> Result<()> {
    let text = steer(&id("resp_123")?, "Prioritize the database rollout.")?;
    let expected = json!({
        "type": "response.steer",
        "previous_response_id": "resp_123",
        "input": [{ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "Prioritize the database rollout." }] }],
    });
    assert_eq!(sent(&text)?, expected);
    Ok(())
}

#[test]
fn a_function_call_is_read_only_from_its_finished_item() -> Result<()> {
    let stream = [
        r#"{"type":"response.output_item.added","response_id":"resp_1234xyz","output_index":0,"item":{"type":"function_call","id":"fc_1234xyz","call_id":"call_1234xyz","name":"get_weather","arguments":""}}"#,
        r#"{"type":"response.function_call_arguments.delta","response_id":"resp_1234xyz","item_id":"fc_1234xyz","output_index":0,"delta":"{\""}"#,
        r#"{"type":"response.function_call_arguments.done","response_id":"resp_1234xyz","item_id":"fc_1234xyz","output_index":0,"arguments":"{\"location\":\"Paris, France\"}"}"#,
    ];
    for message in stream {
        assert!(matches!(read(message)?, Event::Other(_)), "{message}");
    }
    let done = r#"{"type":"response.output_item.done","response_id":"resp_1234xyz","output_index":0,"item":{"type":"function_call","id":"fc_1234xyz","call_id":"call_1234xyz","name":"get_weather","arguments":"{\"location\":\"Paris, France\"}"}}"#;
    let Event::ItemDone(Output::Call {
        call_id,
        name,
        arguments,
    }) = read(done)?
    else {
        bail!("not a call");
    };
    assert_eq!(
        (&*call_id, &*name, &*arguments),
        (
            "call_1234xyz",
            "get_weather",
            r#"{"location":"Paris, France"}"#
        )
    );
    Ok(())
}

#[test]
fn a_message_is_read_as_its_words_refusals_included() -> Result<()> {
    let done = r#"{"type":"response.output_item.done","output_index":0,"sequence_number":4,"item":{"type":"message","id":"msg_123","role":"assistant","status":"completed","content":[{"type":"output_text","text":"Opening ","annotations":[]},{"type":"refusal","refusal":"that I won't."},{"type":"something_new"}]}}"#;
    assert_eq!(
        read(done)?,
        Event::ItemDone(Output::Said("Opening that I won't.".into()))
    );
    let reasoning = r#"{"type":"response.output_item.done","item":{"type":"reasoning","id":"rs_1","encrypted_content":"made-up"}}"#;
    assert_eq!(
        read(reasoning)?,
        Event::ItemDone(Output::Other("reasoning".into()))
    );
    Ok(())
}

#[test]
fn terminal_events_carry_the_response_as_the_reference_shows_it() -> Result<()> {
    let completed = r#"{"type":"response.completed","sequence_number":9,"response":{"id":"resp_1","object":"response","status":"completed","service_tier":"priority","output":[],
        "usage":{"input_tokens":139,"input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0,"cache_write_tokens_details":{"ttl_30m_tokens":0,"ttl_12h_tokens":0}},"output_tokens":438,"output_tokens_details":{"reasoning_tokens":64},"total_tokens":577}}}"#;
    let Event::Completed(response) = read(completed)? else {
        bail!("not completed");
    };
    assert_eq!(response.id, id("resp_1")?);
    assert_eq!(response.service_tier, Some(Served::Fast));
    let usage = response.usage.unwrap_or_default();
    assert_eq!((usage.input_tokens, usage.output_tokens), (139, 438));

    let incomplete = r#"{"type":"response.incomplete","response":{"id":"resp_2","status":"incomplete","incomplete_details":{"reason":"steered"}}}"#;
    let Event::Incomplete(response) = read(incomplete)? else {
        bail!("not incomplete");
    };
    assert_eq!(
        response.incomplete_details.and_then(|d| d.reason),
        Some(Cut::Steered)
    );

    let failed = r#"{"type":"response.failed","response":{"id":"resp_3","status":"failed","error":{"code":"server_error","message":"made-up"},"usage":null}}"#;
    let Event::Failed(response) = read(failed)? else {
        bail!("not failed");
    };
    assert_eq!(
        response.error.and_then(|e| e.code).as_deref(),
        Some("server_error")
    );
    assert_eq!(response.usage, None);
    Ok(())
}

#[test]
fn an_error_keeps_its_status_type_and_code_but_never_its_message() -> Result<()> {
    let message = r#"{"type":"error","status":400,"stream_id":"main","error":{"type":"invalid_request_error","code":"previous_response_not_found","message":"Previous response with id 'resp_abc' not found.","param":"previous_response_id"}}"#;
    let expected = ApiError {
        status: Some(400),
        error_type: Some("invalid_request_error".into()),
        code: Some("previous_response_not_found".into()),
        retry_after: None,
    };
    assert_eq!(read(message)?, Event::Error(expected));
    assert!(!format!("{:?}", read(message)?).contains("resp_abc"));
    Ok(())
}

#[test]
fn retry_after_is_read_in_whole_seconds_and_bounded() -> Result<()> {
    let with = |value: &str| {
        json!({ "type": "error", "status": 429, "error": { "type": "rate_limit_error", "code": "slow_down", "message": "m", "headers": { "Retry-After": value } } })
            .to_string()
    };
    let after = |value: &str| -> Result<Option<Duration>> {
        let Event::Error(error) = read(&with(value))? else {
            bail!("not an error");
        };
        Ok(error.retry_after)
    };
    assert_eq!(after("30")?, Some(Duration::from_secs(30)));
    assert_eq!(after("999999")?, Some(MOST_RETRY_AFTER));
    assert_eq!(after("Wed, 21 Oct 2026 07:28:00 GMT")?, None);
    Ok(())
}

#[test]
fn steering_answers_are_read() -> Result<()> {
    let accepted = r#"{"type":"response.steer.accepted","sequence_number":3,"steer":{"id":"steer_1","previous_response_id":"resp_1"}}"#;
    assert_eq!(read(accepted)?, Event::SteerAccepted);
    let pending = r#"{"type":"response.steer.pending","reason":"waiting_for_required_input","required_input":[{"type":"function_call_output","call_id":"call_1","name":"press"},{"type":"something_new"}],"steer":{"id":"steer_1"},"sequence_number":5}"#;
    assert_eq!(
        read(pending)?,
        Event::SteerPending {
            call_ids: vec!["call_1".into()]
        }
    );
    let failed = r#"{"type":"response.steer.failed","error":{"type":"invalid_request_error","code":"response_already_completed","message":"made-up"},"steer":{"previous_response_id":"resp_1","input":"words"},"sequence_number":6}"#;
    let Event::SteerFailed(error) = read(failed)? else {
        bail!("not a failed steer");
    };
    assert_eq!(error.code.as_deref(), Some("response_already_completed"));
    Ok(())
}

#[test]
fn a_type_not_read_here_is_kept_by_name_and_new_fields_are_skipped() -> Result<()> {
    assert_eq!(
        read(r#"{"type":"response.something_new","whatever":[1,2]}"#)?,
        Event::Other("response.something_new".into())
    );
    assert_eq!(
        read(
            r#"{"type":"response.created","sequence_number":0,"mood":"happy","response":{"id":"resp_9","status":"in_progress","more":{}}}"#
        )?,
        Event::Created(id("resp_9")?)
    );
    Ok(())
}

#[test]
fn only_what_cannot_be_read_is_garbled() {
    let shape = |event: &str| {
        Err(Garbled::Shape {
            event: event.into(),
        })
    };
    let cases = [
        ("not json", Err(Garbled::NotJson)),
        ("[1, 2]", Err(Garbled::NotJson)),
        (r#"{"sequence_number":1}"#, Err(Garbled::NoType)),
        (r#"{"type":7}"#, Err(Garbled::NoType)),
        (
            r#"{"type":"response.output_item.done"}"#,
            shape("response.output_item.done"),
        ),
        (
            r#"{"type":"response.output_item.done","item":{"id":"x"}}"#,
            shape("response.output_item.done"),
        ),
        (
            r#"{"type":"response.output_item.done","item":{"type":"function_call","call_id":"call_1"}}"#,
            shape("response.output_item.done"),
        ),
        (
            r#"{"type":"response.completed","response":{"id":""}}"#,
            shape("response.completed"),
        ),
        (r#"{"type":"error","status":500}"#, shape("error")),
    ];
    for (message, expected) in cases {
        assert_eq!(read(message), expected, "{message}");
    }
}

#[test]
fn what_the_screen_or_the_person_wrote_is_never_printed() {
    let call = Output::Call {
        call_id: "call_1".into(),
        name: "type_text".into(),
        arguments: r#"{"text":"made-up private words"}"#.into(),
    };
    let part = Part::InputText {
        text: "made-up private words".to_owned(),
    };
    let shown = format!(
        "{call:?} {:?} {part:?}",
        Output::Said("made-up private words".into())
    );
    assert!(!shown.contains("private"), "{shown}");
}

#[test]
fn a_refused_upgrade_is_read_from_its_status_header_and_error_body() {
    let body = br#"{"error":{"type":"insufficient_quota","code":"credit_balance_exhausted","message":"made-up","param":null}}"#;
    assert_eq!(
        refusal(429, Some("7"), Some(body)),
        ApiError {
            status: Some(429),
            error_type: Some("insufficient_quota".into()),
            code: Some("credit_balance_exhausted".into()),
            retry_after: Some(Duration::from_secs(7)),
        }
    );
    let bare = ApiError {
        status: Some(502),
        ..ApiError::default()
    };
    assert_eq!(refusal(502, None, Some(b"<html>bad gateway</html>")), bare);
    assert_eq!(refusal(502, Some("soon"), None), bare);
}
