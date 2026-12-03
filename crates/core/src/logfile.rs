//! Append-only log files shared by agent, keeper and renderer.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Append one line. Never fails: a log that cannot be written is dropped.
pub fn append(path: &Path, line: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

/// Log panics to `path` instead of leaving a silent abort.
pub fn install_panic_hook(path: PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        append(&path, &format!("panic: {info}"));
    }));
}

/// Last `n` lines, oldest first. Missing file = empty, never an error.
pub fn tail(path: &Path, n: usize) -> Vec<String> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut lines: Vec<String> = text
        .lines()
        .rev()
        .take(n)
        .map(str::to_string)
        .collect();
    lines.reverse();
    lines
}

#[cfg(test)]
mod tests {
    use super::{append, tail};

    #[test]
    fn append_creates_parent_dirs_and_tail_returns_last_lines() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("nested").join("x.log");
        for i in 0..5 {
            append(&path, &format!("line{i}"));
        }
        assert_eq!(
            tail(&path, 2),
            vec!["line3".to_string(), "line4".to_string()]
        );
        assert_eq!(tail(&path, 99).len(), 5);
    }

    #[test]
    fn tail_of_missing_file_is_empty() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(tail(&dir.path().join("missing.log"), 3).is_empty());
    }
}
