use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::de::DeserializeOwned;

/// Loads and validates a TOML config, overwriting the file with `default` when missing or invalid.
pub(crate) fn load<T, U>(
    path: &Path,
    default: &str,
    mut validate: impl FnMut(T) -> Result<U>,
) -> Result<U>
where
    T: DeserializeOwned,
{
    let loaded = match fs::read_to_string(path) {
        Ok(contents) => parse_and_validate(&contents, &mut validate),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            write_default(path, default)?;
            return parse_default(path, default, &mut validate);
        }
        Err(error) if error.kind() == ErrorKind::InvalidData => {
            Err(format!("Cannot read {}: {error}", path.display()))
        }
        Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
    };

    match loaded {
        Ok(value) => Ok(value),
        Err(error) => {
            tracing::error!(
                path = %path.display(),
                %error,
                "Invalid config file, overwriting with default"
            );
            write_default(path, default)?;
            parse_default(path, default, &mut validate)
        }
    }
}

pub(crate) fn write_default(path: &Path, default: &str) -> Result<()> {
    fs::write(path, default).map_err(|error| format!("Cannot write {}: {error}", path.display()))
}

fn parse_and_validate<T, U>(contents: &str, validate: &mut impl FnMut(T) -> Result<U>) -> Result<U>
where
    T: DeserializeOwned,
{
    let parsed: T = toml::from_str(contents).map_err(|error| error.to_string())?;
    validate(parsed)
}

fn parse_default<T, U>(
    path: &Path,
    default: &str,
    validate: &mut impl FnMut(T) -> Result<U>,
) -> Result<U>
where
    T: DeserializeOwned,
{
    parse_and_validate(default, validate)
        .map_err(|error| format!("Cannot load default {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn validate_positive(config: HashMap<String, u32>) -> Result<HashMap<String, u32>> {
        if config.get("amount").copied().unwrap_or(0) == 0 {
            return Err("amount must be positive".into());
        }
        Ok(config)
    }

    #[test]
    fn loads_existing_config_and_overwrites_missing_or_invalid_files() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-config-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));
        let default = "amount = 1\n";

        let config = load(&path, default, validate_positive).unwrap();
        assert_eq!(config["amount"], 1);
        assert_eq!(fs::read_to_string(&path).unwrap(), default);

        let custom = "amount = 2\n";
        fs::write(&path, custom).unwrap();
        let config = load(&path, default, validate_positive).unwrap();
        assert_eq!(config["amount"], 2);
        assert_eq!(fs::read_to_string(&path).unwrap(), custom);

        fs::write(&path, "amount =\n").unwrap();
        let config = load(&path, default, validate_positive).unwrap();
        assert_eq!(config["amount"], 1);
        assert_eq!(fs::read_to_string(&path).unwrap(), default);

        fs::write(&path, "amount = 0\n").unwrap();
        let config = load(&path, default, validate_positive).unwrap();
        assert_eq!(config["amount"], 1);
        assert_eq!(fs::read_to_string(&path).unwrap(), default);

        fs::write(&path, [0xff, 0xfe, 0xfd]).unwrap();
        let config = load(&path, default, validate_positive).unwrap();
        assert_eq!(config["amount"], 1);
        assert_eq!(fs::read_to_string(&path).unwrap(), default);

        fs::remove_file(&path).unwrap();
    }
}
