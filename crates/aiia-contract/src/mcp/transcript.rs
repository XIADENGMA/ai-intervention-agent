//! What a run of an MCP scenario leaves behind.
//!
//! A golden file is a transcript recorded from the Python server. A verification run produces a
//! second transcript from the Rust binary. The comparison normalizes both, then diffs them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::transcript::Body;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpTranscript {
    pub scenario: String,
    /// Free text: which program produced this transcript.
    pub recorded_with: String,
    /// Empty in a normalized transcript: the placeholders have replaced these values.
    #[serde(default, skip_serializing_if = "McpContext::is_empty")]
    pub context: McpContext,
    pub exchanges: Vec<McpExchange>,
    /// Set when the run stopped before the last step, with the reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aborted: Option<String>,
}

/// Values of the run that the normalizer replaces by placeholders.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct McpContext {
    pub web_port: u16,
    /// State directory of the MCP server.
    pub state_dir: String,
    /// State directory of the Web UI. Empty when no Web UI ran.
    pub web_state_dir: String,
    pub pids: Vec<u32>,
    /// Values captured by `capture` entries.
    pub vars: BTreeMap<String, String>,
}

impl McpContext {
    pub fn is_empty(&self) -> bool {
        self.web_port == 0
            && self.state_dir.is_empty()
            && self.web_state_dir.is_empty()
            && self.pids.is_empty()
            && self.vars.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum McpExchange {
    /// A JSON-RPC message that was sent, and what came back until the answer arrived. The
    /// answer is the last reply. Notifications that came first are the earlier ones.
    Rpc {
        step: String,
        sent: Value,
        replies: Vec<Value>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        timed_out: bool,
        /// The server closed its output before the answer came.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        eof: bool,
    },
    /// What came back for a request that did not wait, or for a line that is not a request.
    Recv {
        step: String,
        replies: Vec<Value>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        timed_out: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        eof: bool,
    },
    /// A line written as it is.
    Raw {
        step: String,
        sent: String,
        replies: Vec<Value>,
    },
    Http {
        step: String,
        method: String,
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<Value>,
        status: u16,
        response: Body,
    },
    /// Counts of the answers to a burst of requests.
    Burst {
        step: String,
        sent: u32,
        answers: BTreeMap<String, Value>,
    },
    /// What some files of the state directory were when the step ran.
    Files {
        step: String,
        files: BTreeMap<String, FileState>,
    },
    /// How the MCP server process ended.
    Exit {
        step: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signal: Option<i32>,
        /// Lines on stdout after the last step. A line that is JSON appears parsed.
        replies: Vec<Value>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        stderr: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        timed_out: bool,
    },
}

/// A file of the state directory as an inspection saw it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FileState {
    pub exists: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub directory: bool,
    /// The permission bits as four octal digits, for something that exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// The text of a file, with bytes that are not UTF-8 replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl McpExchange {
    pub fn step(&self) -> &str {
        match self {
            McpExchange::Rpc { step, .. }
            | McpExchange::Recv { step, .. }
            | McpExchange::Raw { step, .. }
            | McpExchange::Http { step, .. }
            | McpExchange::Burst { step, .. }
            | McpExchange::Files { step, .. }
            | McpExchange::Exit { step, .. } => step,
        }
    }
}
