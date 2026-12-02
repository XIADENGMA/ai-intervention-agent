use std::fmt;

use serde::{Serialize, Serializer};

/// Where a task is in its life. Port of `TaskStatus`.
///
/// A queue only stores the first three. `Removed` exists for events: a task that leaves the
/// queue is announced as moving to `Removed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskStatus {
    Pending,
    Active,
    Completed,
    Removed,
}

impl TaskStatus {
    /// The lower-case word that the JSON file, the API and the events use.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Removed => "removed",
        }
    }
}

impl fmt::Display for TaskStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for TaskStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}
