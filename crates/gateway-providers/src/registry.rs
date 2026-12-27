//! Provider adapter registry.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gateway_core::error::ProviderError;
use gateway_core::model::{ProviderKind, WireProtocol};

use crate::anthropic::AnthropicProvider;
use crate::gemini::GeminiProvider;
use crate::openai::OpenAiProvider;
use crate::{Provider, ProviderContext};

/// Maps provider kinds to concrete wire-protocol adapters.
#[derive(Clone)]
pub struct ProviderRegistry {
    adapters: HashMap<WireProtocol, Arc<dyn Provider>>,
}

impl std::fmt::Debug for ProviderRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderRegistry")
            .field("protocols", &self.adapters.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl ProviderRegistry {
    /// Build the default registry with every built-in adapter registered.
    pub fn new() -> Result<Self, ProviderError> {
        let client = build_http_client()?;
        Ok(Self::with_adapters([
            (
                WireProtocol::OpenAi,
                Arc::new(OpenAiProvider::new(client.clone())) as Arc<dyn Provider>,
            ),
            (
                WireProtocol::Anthropic,
                Arc::new(AnthropicProvider::new(client.clone())) as Arc<dyn Provider>,
            ),
            (
                WireProtocol::Gemini,
                Arc::new(GeminiProvider::new(client)) as Arc<dyn Provider>,
            ),
        ]))
    }

    /// Build a registry from an explicit protocol → adapter map. Useful for
    /// tests and for registering custom adapters without touching handlers.
    pub fn with_adapters<I>(adapters: I) -> Self
    where
        I: IntoIterator<Item = (WireProtocol, Arc<dyn Provider>)>,
    {
        Self {
            adapters: adapters.into_iter().collect(),
        }
    }

    /// Register (or replace) an adapter for a wire protocol.
    pub fn register(&mut self, protocol: WireProtocol, adapter: Arc<dyn Provider>) {
        self.adapters.insert(protocol, adapter);
    }

    /// Resolve the adapter responsible for a provider kind.
    pub fn for_kind(&self, kind: ProviderKind) -> Result<Arc<dyn Provider>, ProviderError> {
        self.adapters
            .get(&kind.wire_protocol())
            .cloned()
            .ok_or_else(|| {
                ProviderError::Unsupported(format!("no adapter registered for {}", kind.label()))
            })
    }

    /// Build a provider context with a per-provider timeout.
    pub fn context<'a>(
        base_url: &'a str,
        api_key: &'a gateway_core::crypto::SecretString,
        timeout_secs: u64,
    ) -> ProviderContext<'a> {
        ProviderContext {
            base_url,
            api_key,
            timeout: Duration::from_secs(timeout_secs),
        }
    }
}

/// Shared reqwest client tuned for gateway upstream calls.
pub fn build_http_client() -> Result<reqwest::Client, ProviderError> {
    reqwest::Client::builder()
        .user_agent(concat!("ai-gateway/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .pool_idle_timeout(Duration::from_secs(90))
        // Redirects could bypass SSRF validation of user-supplied base URLs.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| ProviderError::Network)
}
