//! Minimal A2A (Agent-to-Agent) client used to test-invoke registered
//! external agents.
//!
//! The client posts JSON-RPC 2.0 requests over HTTP and supports both the
//! `python_a2a` `tasks/send` convention and the Google A2A `message/send`
//! method. Callers are responsible for URL validation and SSRF checks before
//! invoking the client.

#![warn(missing_docs)]

mod client;

pub use client::{A2aClient, A2aInvokeContext, A2aInvokeResult};
