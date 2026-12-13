use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::de::DeserializeOwned;

/// Loads a TOML config, preserving invalid files before restoring bundled defaults.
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
            let value = parse_default(path, default, &mut validate)?;
            fs::File::create_new(path)
                .and_then(|mut file| file.write_all(default.as_bytes()))
                .map_err(|error| format!("Cannot create {}: {error}", path.display()))?;
            return Ok(value);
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
                "Invalid config file, restoring default"
            );
            let value = parse_default(path, default, &mut validate)?;
            write_default(path, default)?;
            Ok(value)
        }
    }
}

pub(crate) fn write_default(path: &Path, default: &str) -> Result<()> {
    let original =
        fs::read(path).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let mut backup = path.with_added_extension("bak");
    let mut index = 0;
    loop {
        match fs::File::create_new(&backup) {
            Ok(mut file) => {
                file.write_all(&original)
                    .and_then(|()| file.sync_all())
                    .map_err(|error| format!("Cannot save {}: {error}", backup.display()))?;
                tracing::warn!(path = %backup.display(), "Saved original config");
                break;
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                index += 1;
                backup = path.with_added_extension(format!("bak.{index}"));
            }
            Err(error) => return Err(format!("Cannot create {}: {error}", backup.display())),
        }
    }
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
        assert!(!path.with_added_extension("bak").exists());

        fs::write(&path, "amount =\n").unwrap();
        assert!(load(&path, "amount = 0", validate_positive).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "amount =\n");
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

        for (suffix, original) in [
            ("bak", b"amount =\n".as_slice()),
            ("bak.1", b"amount = 0\n"),
            ("bak.2", &[0xff, 0xfe, 0xfd]),
        ] {
            let backup = path.with_added_extension(suffix);
            assert_eq!(fs::read(&backup).unwrap(), original);
            fs::remove_file(backup).unwrap();
        }
        fs::remove_file(&path).unwrap();
    }
}
