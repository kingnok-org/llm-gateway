//! Domain models, errors, configuration, URL safety helpers and secret
//! encryption shared by the gateway crates.
//!
//! This crate is intentionally free of runtime I/O. It must never depend on
//! `axum`, `sqlx`, `reqwest` or any other networking/storage crate.

#![warn(missing_docs)]

pub mod a2a;
pub mod config;
pub mod crypto;
pub mod error;
pub mod model;
pub mod net;

mod secret;
