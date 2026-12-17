//! The Responses API's WebSocket messages, by the names its reference gives them. What we send is
//! built from types and written whole. What the server sends is read by its `type`: a type not known
//! here is kept by name and never stops the stream, and fields added later are skipped.

use std::fmt;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::openai::protocol::tool::FunctionTool;

/// What every request of one adapter says the same way.
#[derive(Debug)]
pub struct Settings {
    pub model: Box<str>,
    /// Sent with every request: instructions do not carry over from a previous response.
    pub instructions: Box<str>,
    pub tools: Vec<FunctionTool>,
    pub effort: Effort,
    pub tier: Tier,
    /// False lets the model make at most one call in a response.
    pub parallel_calls: bool,
    /// How closely the model looks at each picture; `Original` keeps its coordinates exact.
    pub detail: Detail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    None,
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

/// `Default` is the standard tier; `Fast` costs twice as much.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Default,
    Fast,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Detail {
    Low,
    High,
    Auto,
    Original,
}

#[derive(Clone, Copy, Debug, Serialize)]
struct Reasoning {
    effort: Effort,
}

/// One `response.create`. Nothing is stored on the provider's side, so a chain lives only as long
/// as its connection.
#[derive(Debug, Serialize)]
pub struct Create<'a> {
    model: &'a str,
    instructions: &'a str,
    input: Vec<Item<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    previous_response_id: Option<&'a ResponseId>,
    tools: &'a [FunctionTool],
    parallel_tool_calls: bool,
    reasoning: Reasoning,
    service_tier: Tier,
    store: bool,
    #[serde(skip_serializing_if = "generates")]
    generate: bool,
}

impl<'a> Create<'a> {
    pub fn new(
        settings: &'a Settings,
        previous: Option<&'a ResponseId>,
        input: Vec<Item<'a>>,
    ) -> Self {
        Self {
            model: &settings.model,
            instructions: &settings.instructions,
            input,
            previous_response_id: previous,
            tools: &settings.tools,
            parallel_tool_calls: settings.parallel_calls,
            reasoning: Reasoning {
                effort: settings.effort,
            },
            service_tier: settings.tier,
            store: false,
            generate: true,
        }
    }

    /// Prepares the instructions and tools with no answer; its response id can start the next request.
    pub fn warm_up(settings: &'a Settings) -> Self {
        Self {
            generate: false,
            ..Self::new(settings, None, Vec::new())
        }
    }

    /// # Errors
    /// Never for these types; kept so no path can panic.
    pub fn to_text(&self) -> Result<String, Unwritable> {
        write(&Sent::Create(self))
    }
}

const fn generates(generate: &bool) -> bool {
    *generate
}

/// More words for a response under way. Only the model family that steers takes it.
///
/// # Errors
/// Never for these types; kept so no path can panic.
pub fn steer(previous: &ResponseId, words: &str) -> Result<String, Unwritable> {
    write(&Sent::Steer {
        previous_response_id: previous,
        input: [Item::Message {
            role: Speaker::User,
            content: vec![Part::InputText {
                text: words.to_owned(),
            }],
        }],
    })
}

#[derive(Serialize)]
#[serde(tag = "type")]
enum Sent<'a> {
    #[serde(rename = "response.create")]
    Create(&'a Create<'a>),
    #[serde(rename = "response.steer")]
    Steer {
        previous_response_id: &'a ResponseId,
        input: [Item<'a>; 1],
    },
}

fn write(sent: &Sent<'_>) -> Result<String, Unwritable> {
    serde_json::to_string(sent).map_err(Unwritable)
}

#[derive(Debug, thiserror::Error)]
#[error("a message could not be written as JSON")]
pub struct Unwritable(#[source] serde_json::Error);

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Item<'a> {
    Message { role: Speaker, content: Vec<Part> },
    FunctionCallOutput { call_id: &'a str, output: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Speaker {
    User,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part {
    InputText { text: String },
    InputImage { image_url: String, detail: Detail },
}

/// Parts hold what the screen shows, so only their size is shown.
impl fmt::Debug for Part {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputText { text } => write!(formatter, "InputText({} bytes)", text.len()),
            Self::InputImage { image_url, detail } => {
                write!(
                    formatter,
                    "InputImage({} bytes, {detail:?})",
                    image_url.len()
                )
            }
        }
    }
}

/// The id the server gave a response, sent back to go on from it.
#[derive(Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct ResponseId(Box<str>);

impl ResponseId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ResponseId {
    type Error = BadResponseId;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if (1..=256).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_graphic()) {
            Ok(Self(value.into_boxed_str()))
        } else {
            Err(BadResponseId)
        }
    }
}

impl Serialize for ResponseId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a response id is 1 to 256 visible ASCII characters")]
pub struct BadResponseId;

/// What one server message says.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Created(ResponseId),
    /// An output item is complete; a function call carries its id, name and whole arguments.
    ItemDone(Output),
    Completed(Response),
    Incomplete(Response),
    Failed(Response),
    /// The server refused a message we sent.
    Error(ApiError),
    SteerAccepted,
    /// Steered words wait for the outputs of these calls.
    SteerPending {
        call_ids: Vec<Box<str>>,
    },
    SteerFailed(ApiError),
    /// A type not read here, by its name.
    Other(Box<str>),
}

#[derive(PartialEq, Eq)]
pub enum Output {
    Call {
        call_id: Box<str>,
        name: Box<str>,
        arguments: Box<str>,
    },
    /// The text of an assistant message, its refusals included.
    Said(Box<str>),
    /// An item of a type not read here, by its name.
    Other(Box<str>),
}

/// Arguments and words may repeat what the person typed or the screen shows, so only sizes are shown.
impl fmt::Debug for Output {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Call {
                call_id,
                name,
                arguments,
            } => write!(
                formatter,
                "Call({call_id}, {name}, {} bytes)",
                arguments.len()
            ),
            Self::Said(words) => write!(formatter, "Said({} bytes)", words.len()),
            Self::Other(kind) => write!(formatter, "Other({kind})"),
        }
    }
}

/// A response as its terminal event shows it.
#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Response {
    pub id: ResponseId,
    #[serde(default)]
    pub error: Option<Failure>,
    #[serde(default)]
    pub incomplete_details: Option<Incomplete>,
    #[serde(default)]
    pub usage: Option<Usage>,
    /// The tier that served it, which may be lower than the one asked for.
    #[serde(default)]
    pub service_tier: Option<Served>,
}

/// The message is never read: it may quote what was sent.
#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Failure {
    #[serde(default)]
    pub code: Option<Box<str>>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Incomplete {
    #[serde(default)]
    pub reason: Option<Cut>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
pub enum Cut {
    MaxOutputTokens,
    MaxMessages,
    ContentFilter,
    /// Steered words ended it; a successor response follows on its own.
    Steered,
    ReasoningDeadline,
    Other(Box<str>),
}

impl From<String> for Cut {
    fn from(reason: String) -> Self {
        match reason.as_str() {
            "max_output_tokens" => Self::MaxOutputTokens,
            "max_messages" => Self::MaxMessages,
            "content_filter" => Self::ContentFilter,
            "steered" => Self::Steered,
            "reasoning_deadline_exceeded" => Self::ReasoningDeadline,
            _ => Self::Other(reason.into_boxed_str()),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
pub enum Served {
    Standard,
    /// Also reported under its former name, priority.
    Fast,
    Flex,
    Other(Box<str>),
}

impl From<String> for Served {
    fn from(tier: String) -> Self {
        match tier.as_str() {
            "default" => Self::Standard,
            "fast" | "priority" => Self::Fast,
            "flex" => Self::Flex,
            _ => Self::Other(tier.into_boxed_str()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Usage {
    /// Cached and newly cached tokens are counted in here too.
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub input_tokens_details: Option<InputDetails>,
    /// Reasoning tokens are counted in here too.
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub total_tokens: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct InputDetails {
    #[serde(default)]
    pub cached_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens_details: Option<Writes>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Writes {
    #[serde(default)]
    pub ttl_30m_tokens: u64,
    #[serde(default)]
    pub ttl_12h_tokens: u64,
}

/// An error as the server sent it, without its message, which may quote the request or the key.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ApiError {
    /// The HTTP status, when the server gave one.
    pub status: Option<u16>,
    pub error_type: Option<Box<str>>,
    pub code: Option<Box<str>>,
    pub retry_after: Option<Duration>,
}

/// A server's `Retry-After` is trusted up to this.
pub const MOST_RETRY_AFTER: Duration = Duration::from_secs(600);

/// Why a server message could not be read. The parser's own words are not kept: they may quote the
/// message.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Garbled {
    #[error("a server message is not a JSON object")]
    NotJson,
    #[error("a server message has no type")]
    NoType,
    #[error("a {event} message does not have its documented shape")]
    Shape { event: Box<str> },
}

/// # Errors
/// `Garbled` when the text is not a JSON object with a type, or a type read here does not have its
/// documented shape.
pub fn read(text: &str) -> Result<Event, Garbled> {
    let Ok(Value::Object(mut message)) = serde_json::from_str(text) else {
        return Err(Garbled::NotJson);
    };
    let Some(Value::String(kind)) = message.remove("type") else {
        return Err(Garbled::NoType);
    };
    let body = Value::Object(message);
    let event = match kind.as_str() {
        "response.created" => Event::Created(shaped::<Wrapped<Head>>(&kind, body)?.response.id),
        "response.output_item.done" => Event::ItemDone(item(&kind, body)?),
        "response.completed" => {
            Event::Completed(shaped::<Wrapped<Response>>(&kind, body)?.response)
        }
        "response.incomplete" => {
            Event::Incomplete(shaped::<Wrapped<Response>>(&kind, body)?.response)
        }
        "response.failed" => Event::Failed(shaped::<Wrapped<Response>>(&kind, body)?.response),
        "error" => Event::Error(shaped::<RawError>(&kind, body)?.into()),
        "response.steer.accepted" => Event::SteerAccepted,
        "response.steer.pending" => Event::SteerPending {
            call_ids: shaped::<Pending>(&kind, body)?.call_ids(),
        },
        "response.steer.failed" => Event::SteerFailed(shaped::<RawError>(&kind, body)?.into()),
        _ => Event::Other(kind.into_boxed_str()),
    };
    Ok(event)
}

fn shaped<T: DeserializeOwned>(kind: &str, body: Value) -> Result<T, Garbled> {
    serde_json::from_value(body).map_err(|_| Garbled::Shape { event: kind.into() })
}

#[derive(Deserialize)]
struct Wrapped<T> {
    response: T,
}

#[derive(Deserialize)]
struct Head {
    id: ResponseId,
}

#[derive(Deserialize)]
struct ItemDone {
    item: Map<String, Value>,
}

fn item(kind: &str, body: Value) -> Result<Output, Garbled> {
    let mut item = shaped::<ItemDone>(kind, body)?.item;
    let Some(Value::String(item_type)) = item.remove("type") else {
        return Err(Garbled::Shape { event: kind.into() });
    };
    let body = Value::Object(item);
    Ok(match item_type.as_str() {
        "function_call" => {
            let call = shaped::<RawCall>(kind, body)?;
            Output::Call {
                call_id: call.call_id.into_boxed_str(),
                name: call.name.into_boxed_str(),
                arguments: call.arguments.into_boxed_str(),
            }
        }
        "message" => Output::Said(shaped::<RawMessage>(kind, body)?.text()),
        _ => Output::Other(item_type.into_boxed_str()),
    })
}

#[derive(Deserialize)]
struct RawCall {
    call_id: String,
    name: String,
    arguments: String,
}

#[derive(Deserialize)]
struct RawMessage {
    #[serde(default)]
    content: Vec<RawContent>,
}

impl RawMessage {
    fn text(self) -> Box<str> {
        let parts: Vec<String> = self
            .content
            .into_iter()
            .filter_map(|part| match part {
                RawContent::Text { text } => Some(text),
                RawContent::Refusal { refusal } => Some(refusal),
                RawContent::Other => None,
            })
            .collect();
        parts.concat().into_boxed_str()
    }
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum RawContent {
    #[serde(rename = "output_text")]
    Text { text: String },
    #[serde(rename = "refusal")]
    Refusal { refusal: String },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct RawError {
    #[serde(default)]
    status: Option<u16>,
    error: RawDetail,
}

#[derive(Deserialize)]
struct RawDetail {
    #[serde(rename = "type", default)]
    error_type: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    headers: Option<Map<String, Value>>,
}

impl From<RawError> for ApiError {
    fn from(raw: RawError) -> Self {
        let retry_after = raw.error.headers.as_ref().and_then(retry_after);
        Self {
            status: raw.status,
            error_type: raw.error.error_type.map(String::into_boxed_str),
            code: raw.error.code.map(String::into_boxed_str),
            retry_after,
        }
    }
}

fn retry_after(headers: &Map<String, Value>) -> Option<Duration> {
    let (_, value) = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))?;
    seconds(value.as_str()?)
}

/// Only whole seconds are read; a date in their place is ignored.
fn seconds(value: &str) -> Option<Duration> {
    let seconds: u64 = value.trim().parse().ok()?;
    Some(Duration::from_secs(seconds).min(MOST_RETRY_AFTER))
}

/// An HTTP answer that refused to open the connection, read like an error event. A body that is not
/// the documented error envelope still gives the status.
pub fn refusal(status: u16, retry_after: Option<&str>, body: Option<&[u8]>) -> ApiError {
    let detail = body
        .and_then(|body| serde_json::from_slice::<RawBody>(body).ok())
        .map(|body| body.error);
    let (error_type, code) = detail.map_or((None, None), |detail| (detail.error_type, detail.code));
    ApiError {
        status: Some(status),
        error_type: error_type.map(String::into_boxed_str),
        code: code.map(String::into_boxed_str),
        retry_after: retry_after.and_then(seconds),
    }
}

#[derive(Deserialize)]
struct RawBody {
    error: RawDetail,
}

#[derive(Deserialize)]
struct Pending {
    #[serde(default)]
    required_input: Vec<Stub>,
}

#[derive(Deserialize)]
struct Stub {
    #[serde(default)]
    call_id: Option<String>,
}

impl Pending {
    fn call_ids(self) -> Vec<Box<str>> {
        self.required_input
            .into_iter()
            .filter_map(|stub| stub.call_id.map(String::into_boxed_str))
            .collect()
    }
}
