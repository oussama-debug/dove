use crate::ParseError;
use crate::live::CallId;

/// A planner asked for this tool with these arguments. The tool checks the arguments against its
/// own schema; this only bounds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCall {
    pub id: CallId,
    pub tool: ToolName,
    pub arguments: Arguments,
}

/// 1 to 64 lowercase ASCII letters, digits or underscores, as tools are named.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ToolName(Box<str>);

impl ToolName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<&str> for ToolName {
    type Error = ParseError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let allowed = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_';
        if (1..=64).contains(&value.len()) && value.bytes().all(allowed) {
            Ok(Self(value.into()))
        } else {
            Err(ParseError::ToolName)
        }
    }
}

/// A tool call's arguments as the planner wrote them: one JSON object of at most 64 KiB.
#[derive(Clone, PartialEq, Eq)]
pub struct Arguments(Box<str>);

impl Arguments {
    pub const MOST_BYTES: usize = 64 * 1024;

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<&str> for Arguments {
    type Error = ParseError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let object = value.trim_start().starts_with('{') && value.trim_end().ends_with('}');
        if object && value.len() <= Self::MOST_BYTES {
            Ok(Self(value.into()))
        } else {
            Err(ParseError::Arguments)
        }
    }
}

/// Arguments may hold what the person typed or said, so only their size is shown.
impl std::fmt::Debug for Arguments {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Arguments({} bytes)", self.0.len())
    }
}
