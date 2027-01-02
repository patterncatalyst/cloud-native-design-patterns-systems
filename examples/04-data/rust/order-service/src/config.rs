//! Configuration read from the environment.
//!
//! The variable name matches the C++ service, so the same compose file and
//! `verify.sh` work against either one.

/// Default connection string, matching the compose stack.
const DEFAULT_PG_CONNINFO: &str = "postgresql://appuser:apppass@postgres:5432/appdb";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub pg_conninfo: String,
}

impl Config {
    /// Reads the process environment.
    pub fn from_env() -> Self {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads configuration through `lookup`, so tests can supply values
    /// without touching the process environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        Self {
            pg_conninfo: lookup("PG_CONNINFO").unwrap_or_else(|| DEFAULT_PG_CONNINFO.to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_applies_when_nothing_is_set() {
        assert_eq!(
            Config::from_lookup(|_| None).pg_conninfo,
            DEFAULT_PG_CONNINFO
        );
    }

    #[test]
    fn the_environment_value_overrides_the_default() {
        let cfg = Config::from_lookup(|name| {
            (name == "PG_CONNINFO").then(|| "postgresql://u:p@db:5432/x".to_owned())
        });
        assert_eq!(cfg.pg_conninfo, "postgresql://u:p@db:5432/x");
    }
}
