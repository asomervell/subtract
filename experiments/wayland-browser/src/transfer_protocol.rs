use serde::{Deserialize, Serialize};

pub(crate) const HEADER: &str = "x-subtract-file-transfer";
pub(crate) const CHUNK: usize = 64 * 1024;
pub(crate) const MAX_SIZE: u64 = 32 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Request {
    List,
    Upload { name: String, size: u64 },
    Download { name: String },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Response {
    Files { names: Vec<String> },
    Ready { size: u64 },
    Complete,
    Error { message: String },
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 120
        && !name.starts_with('.')
        && name.trim() == name
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_visible_file_names_and_rejects_paths() {
        for name in ["report.txt", "Résumé final.pdf"] {
            assert!(valid_name(name));
        }
        for name in [
            "",
            ".",
            "..",
            ".env",
            "../top.txt",
            "/tmp",
            "a\\b",
            "C:a",
            "line\n",
        ] {
            assert!(!valid_name(name));
        }
    }
}
