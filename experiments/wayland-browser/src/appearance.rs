//! Session appearance preferences consumed by the Linux toolkit.

use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
    process::Command,
};

use serde::Deserialize;

/// A client preference for the Linux session's appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorScheme {
    Light,
    Dark,
}

/// Apply an appearance preference when the host configures a scheme file.
///
/// # Errors
/// Returns an I/O error if the configured preference cannot be replaced.
pub fn apply(scheme: ColorScheme) -> io::Result<()> {
    let Some(path) = env::var_os("SUBTRACT_COLOR_SCHEME_FILE").map(PathBuf::from) else {
        return Ok(());
    };
    apply_at(&path, scheme)?;
    if env::var_os("SUBTRACT_SYNC_GTK_SCHEME").is_some_and(|value| value == "1") {
        let preference = match scheme {
            ColorScheme::Light => "prefer-light",
            ColorScheme::Dark => "prefer-dark",
        };
        let status = Command::new("gsettings")
            .args([
                "set",
                "org.gnome.desktop.interface",
                "color-scheme",
                preference,
            ])
            .status()?;
        if !status.success() {
            return Err(io::Error::other(format!("gsettings exited with {status}")));
        }
    }
    Ok(())
}

fn apply_at(path: &std::path::Path, scheme: ColorScheme) -> io::Result<()> {
    let value = match scheme {
        ColorScheme::Light => "false",
        ColorScheme::Dark => "true",
    };
    match fs::read_to_string(path) {
        Ok(previous) if previous.trim() == value => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid scheme file path"))?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    writeln!(temporary, "{value}")?;
    temporary.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_only_when_the_toolkit_preference_changes() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("is_dark");
        fs::write(&path, "false")?;
        apply_at(&path, ColorScheme::Light)?;
        assert_eq!(fs::read_to_string(&path)?, "false");
        apply_at(&path, ColorScheme::Dark)?;
        assert_eq!(fs::read_to_string(&path)?, "true\n");
        apply_at(&path, ColorScheme::Light)?;
        assert_eq!(fs::read_to_string(&path)?, "false\n");
        Ok(())
    }
}
