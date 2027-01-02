//! Configuration read from the environment.
//!
//! `PG_CONNINFO`, `KAFKA_BOOTSTRAP` and `INVENTORY_ADDR` match the C++ service,
//! so the same `verify.sh` works against either one (each stack has its own
//! compose file).
//! `PG_POOL_SIZE` is Rust only.

/// Default connection string, matching the compose stack.
const DEFAULT_PG_CONNINFO: &str = "postgresql://appuser:apppass@postgres:5432/appdb";
const DEFAULT_KAFKA_BOOTSTRAP: &str = "kafka:9094";
const DEFAULT_INVENTORY_ADDR: &str = "inventory:50051";

/// Default pooled connection limit.
const DEFAULT_POOL_SIZE: u32 = 4;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("{name} must be a positive integer, got {value:?}")]
    InvalidPoolSize { name: &'static str, value: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub pg_conninfo: String,
    pub pool_size: u32,
    pub kafka_bootstrap: String,
    pub inventory_addr: String,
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
            None => DEFAULT_POOL_SIZE,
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
        let or_default =
            |name: &str, default: &str| lookup(name).unwrap_or_else(|| default.to_owned());
        Ok(Self {
            pg_conninfo: or_default("PG_CONNINFO", DEFAULT_PG_CONNINFO),
            pool_size,
            kafka_bootstrap: or_default("KAFKA_BOOTSTRAP", DEFAULT_KAFKA_BOOTSTRAP),
            inventory_addr: or_default("INVENTORY_ADDR", DEFAULT_INVENTORY_ADDR),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_apply_when_nothing_is_set() {
        let cfg = Config::from_lookup(|_| None).unwrap();
        assert_eq!(cfg.pg_conninfo, DEFAULT_PG_CONNINFO);
        assert_eq!(cfg.pool_size, 4);
        assert_eq!(cfg.kafka_bootstrap, "kafka:9094");
        assert_eq!(cfg.inventory_addr, "inventory:50051");
    }

    #[test]
    fn environment_values_override_defaults() {
        let cfg = Config::from_lookup(|name| match name {
            "PG_CONNINFO" => Some("postgresql://u:p@db:5432/x".to_owned()),
            "PG_POOL_SIZE" => Some("8".to_owned()),
            "KAFKA_BOOTSTRAP" => Some("broker:9092".to_owned()),
            "INVENTORY_ADDR" => Some("stock:6000".to_owned()),
            _ => None,
        })
        .unwrap();
        assert_eq!(cfg.pg_conninfo, "postgresql://u:p@db:5432/x");
        assert_eq!(cfg.pool_size, 8);
        assert_eq!(cfg.kafka_bootstrap, "broker:9092");
        assert_eq!(cfg.inventory_addr, "stock:6000");
    }

    #[test]
    fn a_bad_pool_size_is_rejected() {
        for bad in ["0", "-1", "many", ""] {
            let err = Config::from_lookup(|name| (name == "PG_POOL_SIZE").then(|| bad.to_owned()))
                .unwrap_err();
            assert!(matches!(err, ConfigError::InvalidPoolSize { .. }), "{bad}");
        }
    }
}
