use std::net::SocketAddr;
use std::path::PathBuf;

use axum::http::HeaderValue;
use rsi_agent::{ModelMode, ModelSettings, Secret};
use rsi_evolve::Prices;
use thiserror::Error;

const DEFAULT_BIND: &str = "127.0.0.1:8080";
const DEFAULT_DATA_DIR: &str = "data";
const DEFAULT_WEB_DIR: &str = "web/out";
const DEFAULT_MODEL_NAME: &str = "glm-5.3-flash";
const DEFAULT_BUDGET_USD: f64 = 1.0;
const DEFAULT_PRICE_IN: f64 = 0.15;
const DEFAULT_PRICE_OUT: f64 = 0.50;
const DEFAULT_LIQUID_BASE_URL: &str = "https://api.liquid.ai/decisions/v1/systemone";
const DEFAULT_LIQUID_MODEL: &str = "d1.2-ultra";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("{0} is not valid: {1}")]
    Invalid(&'static str, String),
    #[error("{0} is required in {1} mode")]
    Missing(&'static str, &'static str),
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind: SocketAddr,
    pub data_dir: PathBuf,
    pub web_dir: PathBuf,
    pub cors_origins: Vec<String>,
    pub model: ModelSettings,
    pub budget_usd: f64,
    pub prices: Prices,
    pub exa_api_key: Option<Secret>,
    pub liquid_api_key: Option<Secret>,
    pub liquid_base_url: String,
    pub liquid_model: String,
}

impl ServerConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let text = |key: &str| {
            lookup(key)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let bind_text = text("RSI_BIND").unwrap_or_else(|| DEFAULT_BIND.to_owned());
        let bind = bind_text
            .parse::<SocketAddr>()
            .map_err(|error| ConfigError::Invalid("RSI_BIND", error.to_string()))?;
        let mode_text = text("RSI_MODEL_MODE").unwrap_or_else(|| "offline".to_owned());
        let mode = ModelMode::parse(&mode_text).ok_or_else(|| {
            ConfigError::Invalid(
                "RSI_MODEL_MODE",
                "expected gateway, direct or offline".to_owned(),
            )
        })?;
        let api_key = match mode {
            ModelMode::Direct => Some(Secret::new(
                text("RSI_MODEL_API_KEY")
                    .ok_or(ConfigError::Missing("RSI_MODEL_API_KEY", "direct"))?,
            )),
            _ => None,
        };
        let base_url = text("RSI_MODEL_BASE_URL");
        if mode != ModelMode::Offline && base_url.is_none() {
            return Err(ConfigError::Missing("RSI_MODEL_BASE_URL", mode.as_str()));
        }
        let budget_usd = number(&text, "RSI_BUDGET_USD", DEFAULT_BUDGET_USD)?;
        if !budget_usd.is_finite() || budget_usd < 0.0 {
            return Err(ConfigError::Invalid(
                "RSI_BUDGET_USD",
                "expected a finite, non-negative amount".to_owned(),
            ));
        }
        let prices = Prices::new(
            number(&text, "RSI_PRICE_IN_PER_M", DEFAULT_PRICE_IN)?,
            number(&text, "RSI_PRICE_OUT_PER_M", DEFAULT_PRICE_OUT)?,
        )
        .map_err(|error| ConfigError::Invalid("RSI_PRICE_*_PER_M", error.to_string()))?;
        let cors_origins: Vec<String> = text("RSI_CORS_ORIGINS")
            .map(|list| {
                list.split(',')
                    .map(str::trim)
                    .filter(|origin| !origin.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        for origin in &cors_origins {
            HeaderValue::from_str(origin)
                .map_err(|error| ConfigError::Invalid("RSI_CORS_ORIGINS", error.to_string()))?;
        }
        Ok(Self {
            bind,
            data_dir: text("RSI_DATA_DIR")
                .unwrap_or_else(|| DEFAULT_DATA_DIR.to_owned())
                .into(),
            web_dir: text("RSI_WEB_DIR")
                .unwrap_or_else(|| DEFAULT_WEB_DIR.to_owned())
                .into(),
            cors_origins,
            model: ModelSettings {
                mode,
                base_url,
                name: text("RSI_MODEL_NAME").unwrap_or_else(|| DEFAULT_MODEL_NAME.to_owned()),
                api_key,
            },
            budget_usd,
            prices,
            exa_api_key: text("RSI_EXA_API_KEY").map(Secret::new),
            liquid_api_key: text("RSI_LIQUID_API_KEY").map(Secret::new),
            liquid_base_url: text("RSI_LIQUID_BASE_URL")
                .unwrap_or_else(|| DEFAULT_LIQUID_BASE_URL.to_owned()),
            liquid_model: text("RSI_LIQUID_MODEL")
                .unwrap_or_else(|| DEFAULT_LIQUID_MODEL.to_owned()),
        })
    }
}

fn number(
    text: &impl Fn(&str) -> Option<String>,
    key: &'static str,
    default: f64,
) -> Result<f64, ConfigError> {
    match text(key) {
        Some(value) => value
            .parse::<f64>()
            .map_err(|error| ConfigError::Invalid(key, error.to_string())),
        None => Ok(default),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn defaults_are_offline_and_local() -> Result<(), ConfigError> {
        let config = ServerConfig::from_lookup(lookup(&[]))?;
        assert_eq!(config.bind.to_string(), "127.0.0.1:8080");
        assert_eq!(config.model.mode, ModelMode::Offline);
        assert_eq!(config.model.name, "glm-5.3-flash");
        assert!(config.cors_origins.is_empty());
        assert!((config.budget_usd - 1.0).abs() < f64::EPSILON);
        Ok(())
    }

    #[test]
    fn direct_mode_needs_the_key_and_gateway_needs_the_base_url() {
        assert!(
            ServerConfig::from_lookup(lookup(&[
                ("RSI_MODEL_MODE", "direct"),
                ("RSI_MODEL_BASE_URL", "https:/x")
            ]))
            .is_err()
        );
        assert!(ServerConfig::from_lookup(lookup(&[("RSI_MODEL_MODE", "gateway")])).is_err());
        assert!(ServerConfig::from_lookup(lookup(&[("RSI_MODEL_MODE", "teleport")])).is_err());
    }

    #[test]
    fn the_key_is_read_only_in_direct_mode() -> Result<(), ConfigError> {
        let gateway = ServerConfig::from_lookup(lookup(&[
            ("RSI_MODEL_MODE", "gateway"),
            ("RSI_MODEL_BASE_URL", "https:/x"),
            ("RSI_MODEL_API_KEY", "secret"),
        ]))?;
        assert!(gateway.model.api_key.is_none());
        let direct = ServerConfig::from_lookup(lookup(&[
            ("RSI_MODEL_MODE", "direct"),
            ("RSI_MODEL_BASE_URL", "https:/x"),
            ("RSI_MODEL_API_KEY", "secret"),
        ]))?;
        assert!(direct.model.api_key.is_some());
        Ok(())
    }

    #[test]
    fn cors_origins_are_split_and_trimmed() -> Result<(), ConfigError> {
        let config = ServerConfig::from_lookup(lookup(&[(
            "RSI_CORS_ORIGINS",
            " https:/a.example , ,https:/b.example ",
        )]))?;
        assert_eq!(
            config.cors_origins,
            vec!["https:/a.example", "https:/b.example"]
        );
        Ok(())
    }
}
