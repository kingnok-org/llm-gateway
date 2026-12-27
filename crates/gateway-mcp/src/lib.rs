//! Minimal MCP (Model Context Protocol) client used to register upstream MCP
//! servers and discover / call their tools.
//!
//! Only the MCP Streamable HTTP transport (JSON-RPC 2.0 over HTTP POST with
//! JSON or SSE responses) is implemented. Callers are responsible for URL
//! validation and SSRF checks before invoking the client.

#![warn(missing_docs)]

mod client;

pub use client::{MCP_PROTOCOL_VERSION, McpClient, McpServerContext};
