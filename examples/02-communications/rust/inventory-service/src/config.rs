//! Configuration read from the environment.
//!
//! `INITIAL_STOCK` matches the C++ service: the quantity a SKU starts with the
//! first time it is reserved.

/// Default starting stock per SKU, matching the compose stack.
const DEFAULT_INITIAL_STOCK: i32 = 100;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("{name} must be a positive integer, got {value:?}")]
    InvalidInitialStock { name: &'static str, value: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub initial_stock: i32,
}

impl Config {
    /// Reads the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads configuration through `lookup`, so tests can supply values
    /// without touching the process environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let initial_stock = match lookup("INITIAL_STOCK") {
            None => DEFAULT_INITIAL_STOCK,
            Some(raw) => match raw.trim().parse::<i32>() {
                Ok(n) if n > 0 => n,
                _ => {
                    return Err(ConfigError::InvalidInitialStock {
                        name: "INITIAL_STOCK",
                        value: raw,
                    });
                }
            },
        };
        Ok(Self { initial_stock })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_100() {
        let cfg = Config::from_lookup(|_| None).unwrap();
        assert_eq!(cfg.initial_stock, 100);
    }

    #[test]
    fn the_environment_overrides_the_default() {
        let cfg =
            Config::from_lookup(|name| (name == "INITIAL_STOCK").then(|| "7".to_owned())).unwrap();
        assert_eq!(cfg.initial_stock, 7);
    }

    #[test]
    fn a_bad_initial_stock_is_rejected() {
        for bad in ["0", "-3", "lots", "", "99999999999"] {
            let err = Config::from_lookup(|name| (name == "INITIAL_STOCK").then(|| bad.to_owned()))
                .unwrap_err();
            assert!(
                matches!(err, ConfigError::InvalidInitialStock { .. }),
                "{bad}"
            );
        }
    }
}
