//! Shared request and response types for the `mediaorgd` HTTP API.
//!
//! Filled in during phase 2, when the service endpoints are built.

use serde::{Deserialize, Serialize};

/// Response body of `GET /status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub version: String,
    pub uptime_secs: u64,
    pub watching: bool,
    pub last_scan: Option<String>,
    pub file_count: u64,
}
