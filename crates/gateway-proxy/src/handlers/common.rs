//! Shared validation and formatting helpers for admin handlers.

use chrono::SecondsFormat;

use crate::error::ApiError;
use crate::state::AppState;

/// Format a timestamp as RFC 3339 with millisecond precision.
pub(crate) fn format_timestamp(value: chrono::DateTime<chrono::Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Trim and validate a display name shared by directory resources.
pub(crate) fn validate_name(raw: &str, label: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(ApiError::validation(format!("{label}名称不能为空")));
    }
    if name.chars().count() > 64 {
        return Err(ApiError::validation(format!(
            "{label}名称不能超过 64 个字符"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(ApiError::validation(format!("{label}名称不能包含控制字符")));
    }
    Ok(name.to_owned())
}

/// Trim and validate an optional free-text description.
pub(crate) fn validate_description(raw: &str, label: &str) -> Result<String, ApiError> {
    let text = raw.trim();
    if text.chars().count() > 500 {
        return Err(ApiError::validation(format!("{label}不能超过 500 个字符")));
    }
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(ApiError::validation(format!("{label}不能包含控制字符")));
    }
    Ok(text.to_owned())
}

/// Normalize an optional id: blank strings become `None`.
pub(crate) fn normalize_optional_id(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Deduplicate and validate associated provider ids. At least one configured
/// provider is required.
pub(crate) async fn validate_provider_ids(
    state: &AppState,
    raw: &[String],
) -> Result<Vec<String>, ApiError> {
    let mut provider_ids: Vec<String> = Vec::new();
    for item in raw {
        let id = item.trim();
        if id.is_empty() {
            continue;
        }
        if !provider_ids.iter().any(|existing| existing == id) {
            provider_ids.push(id.to_owned());
        }
    }
    if provider_ids.is_empty() {
        return Err(ApiError::validation("请至少关联 1 个供应商"));
    }
    let providers = state.list_provider_configs().await;
    for provider_id in &provider_ids {
        if !providers.iter().any(|provider| provider.id == *provider_id) {
            return Err(ApiError::validation("关联的供应商不存在"));
        }
    }
    Ok(provider_ids)
}
