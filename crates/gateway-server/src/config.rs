//! Environment-based configuration loading.

use std::env;
use std::str::FromStr;

use anyhow::{Context, Result, bail};
use gateway_core::config::{
    DEFAULT_A2A_MAX_AGE_SECS, DEFAULT_A2A_PRUNE_INTERVAL_SECS, DEFAULT_MAX_BODY_BYTES, Settings,
};
use gateway_core::crypto::{SecretCipher, SecretString};

/// Load settings from `.env` (if present) and process environment variables.
///
/// Real environment variables take precedence over `.env`, matching dotenvy's
/// default behaviour.
pub fn load_settings() -> Result<Settings> {
    dotenvy::dotenv().ok();

    let host = env_optional("GATEWAY_HOST").unwrap_or_else(|| "127.0.0.1".to_owned());
    let port = env_parse::<u16>("GATEWAY_PORT", 8080)?;
    let database_url =
        env_optional("DATABASE_URL").unwrap_or_else(|| "sqlite://data/gateway.db".to_owned());
    let max_body_bytes = env_parse::<usize>("GATEWAY_MAX_BODY_BYTES", DEFAULT_MAX_BODY_BYTES)?;
    let a2a_max_age_secs = env_parse::<u64>("GATEWAY_A2A_MAX_AGE_SECS", DEFAULT_A2A_MAX_AGE_SECS)?;
    if a2a_max_age_secs == 0 {
        bail!("环境变量 GATEWAY_A2A_MAX_AGE_SECS 必须大于 0");
    }
    let a2a_prune_interval_secs = env_parse::<u64>(
        "GATEWAY_A2A_PRUNE_INTERVAL_SECS",
        DEFAULT_A2A_PRUNE_INTERVAL_SECS,
    )?;
    if a2a_prune_interval_secs == 0 {
        bail!("环境变量 GATEWAY_A2A_PRUNE_INTERVAL_SECS 必须大于 0");
    }

    let master_key = env_optional("GATEWAY_MASTER_KEY").context(
        "GATEWAY_MASTER_KEY 未设置。请运行 scripts/bootstrap.ps1 生成 .env，或参考 .env.example 生成 32 字节 Base64 密钥",
    )?;
    SecretCipher::from_base64(&master_key)
        .context("GATEWAY_MASTER_KEY 无效：需要 32 字节随机数的标准 Base64 编码")?;

    let admin_token = env_optional("GATEWAY_ADMIN_TOKEN").map(SecretString::new);
    let allow_private_upstreams = env_bool("GATEWAY_ALLOW_PRIVATE_UPSTREAMS", false)?;
    let cors_origins = env_optional("GATEWAY_CORS_ORIGINS")
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|origin| !origin.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_else(|| {
            vec![
                "http://localhost:5173".to_owned(),
                "http://127.0.0.1:5173".to_owned(),
            ]
        });

    Ok(Settings {
        host,
        port,
        database_url,
        master_key: SecretString::new(master_key),
        admin_token,
        allow_private_upstreams,
        cors_origins,
        max_body_bytes,
        a2a_max_age_secs,
        a2a_prune_interval_secs,
    })
}

fn env_optional(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn env_parse<T>(name: &str, default: T) -> Result<T>
where
    T: FromStr,
    T::Err: std::fmt::Display,
{
    match env_optional(name) {
        Some(raw) => raw
            .parse::<T>()
            .map_err(|error| anyhow::anyhow!("环境变量 {name} 无效：{error}")),
        None => Ok(default),
    }
}

fn env_bool(name: &str, default: bool) -> Result<bool> {
    match env_optional(name) {
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Ok(true),
            "0" | "false" | "no" | "off" => Ok(false),
            _ => Err(anyhow::anyhow!(
                "环境变量 {name} 无效：期望 true/false，实际为 `{raw}`"
            )),
        },
        None => Ok(default),
    }
}
