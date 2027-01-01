//! Configuration read from the environment (twelve-factor III).
//!
//! The variable names match the other language ports of this example, so the
//! same compose file and `verify.sh` work against any of them.

use std::time::Duration;

/// Default connection string, matching the compose stack.
const DEFAULT_PG_CONNINFO: &str = "postgresql://appuser:apppass@postgres:5432/appdb";

/// How long a request waits for a free pooled connection.
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("{name} must be a positive integer, got {value:?}")]
    InvalidPoolSize { name: &'static str, value: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub pg_conninfo: String,
    pub pool_size: u32,
    pub version: String,
    pub acquire_timeout: Duration,
}

impl Config {
    /// Reads the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads configuration through `lookup`, so tests can supply values
    /// without touching the process environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let pool_size = match lookup("PG_POOL_SIZE") {
            None => 4,
            Some(raw) => match raw.trim().parse::<u32>() {
                Ok(n) if n > 0 => n,
                _ => {
                    return Err(ConfigError::InvalidPoolSize {
                        name: "PG_POOL_SIZE",
                        value: raw,
                    });
                }
            },
        };
        Ok(Self {
            pg_conninfo: lookup("PG_CONNINFO").unwrap_or_else(|| DEFAULT_PG_CONNINFO.to_owned()),
            pool_size,
            version: lookup("SERVICE_VERSION").unwrap_or_else(|| "1.0.0".to_owned()),
            acquire_timeout: ACQUIRE_TIMEOUT,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_apply_when_nothing_is_set() {
        let cfg = Config::from_lookup(|_| None).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(cfg.pg_conninfo, DEFAULT_PG_CONNINFO);
        assert_eq!(cfg.pool_size, 4);
        assert_eq!(cfg.version, "1.0.0");
    }

    #[test]
    fn environment_values_override_defaults() {
        let cfg = Config::from_lookup(|name| match name {
            "PG_CONNINFO" => Some("postgresql://u:p@db:5432/x".to_owned()),
            "PG_POOL_SIZE" => Some("8".to_owned()),
            "SERVICE_VERSION" => Some("2.3.4".to_owned()),
            _ => None,
        })
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(cfg.pg_conninfo, "postgresql://u:p@db:5432/x");
        assert_eq!(cfg.pool_size, 8);
        assert_eq!(cfg.version, "2.3.4");
    }

    #[test]
    fn a_bad_pool_size_is_rejected() {
        for bad in ["0", "-1", "many", ""] {
            let result =
                Config::from_lookup(|name| (name == "PG_POOL_SIZE").then(|| bad.to_owned()));
            assert!(result.is_err(), "{bad:?} should be rejected");
        }
    }
}
