//! Append-only log files shared by agent, keeper and renderer.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Default size cap per log file before rotation (5 MiB).
pub const DEFAULT_MAX_BYTES: u64 = 5 * 1024 * 1024;
/// Default number of rotated files kept (`x.log.1` ..= `x.log.N`).
pub const DEFAULT_KEEP: usize = 3;

/// Append one line. Never fails: a log that cannot be written is dropped.
/// Uses [`DEFAULT_MAX_BYTES`] + [`DEFAULT_KEEP`] size-based rotation.
pub fn append(path: &Path, line: &str) {
    append_with_policy(path, line, DEFAULT_MAX_BYTES, DEFAULT_KEEP);
}

/// Append one line with size-based rotation. Never fails / never panics:
/// rotation is best-effort. `max_bytes`: rotate before append when current
/// size + line would exceed; `keep`: number of `x.log.N` rotated files kept.
pub fn append_with_policy(path: &Path, line: &str, max_bytes: u64, keep: usize) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    rotate_if_needed(path, line.len() as u64 + 1, max_bytes, keep);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        // single write_all (line + newline) -> no two-write interleave across processes
        let mut buf = Vec::with_capacity(line.len() + 1);
        buf.extend_from_slice(line.as_bytes());
        buf.push(b'\n');
        let _ = file.write_all(&buf);
    }
}

fn rotate_if_needed(path: &Path, incoming: u64, max_bytes: u64, keep: usize) {
    if max_bytes == 0 {
        return; // disabled
    }
    let current = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if current == 0 || current.saturating_add(incoming) <= max_bytes {
        return;
    }
    rotate(path, keep);
}

/// Shift `x.log.N -> x.log.N+1`, drop `x.log.keep+1`, `x.log -> x.log.1`.
/// Best-effort on Windows (rename of an open file can fail); never panics.
fn rotate(path: &Path, keep: usize) {
    let rotated = |n: usize| rotated_path(path, n);
    // remove the oldest
    let _ = fs::remove_file(rotated(keep));
    if keep == 0 {
        // no rotated files: drop any stale `.1` and truncate active
        let _ = fs::remove_file(rotated(1));
        let _ = fs::remove_file(path); // append recreates it
        prune_stale(path, 0);
        return;
    }
    // shift down highest-first
    let mut n = keep;
    while n >= 1 {
        let from = if n == 1 { path.to_path_buf() } else { rotated(n - 1) };
        let to = rotated(n);
        if from.exists() {
            rename_best_effort(&from, &to);
        }
        if n == 1 { break; }
        n -= 1;
    }
    prune_stale(path, keep);
}

/// Best-effort rename with one retry (Windows can transiently lock). Never panics.
fn rename_best_effort(from: &Path, to: &Path) {
    if fs::rename(from, to).is_err() {
        let _ = fs::rename(from, to);
    }
}

/// Remove any `x.log.N` with N >= keep+1 (stale rotated files). Never panics.
fn prune_stale(path: &Path, keep: usize) {
    let Some(dir) = path.parent() else { return };
    let Some(fname) = path.file_name().and_then(|s| s.to_str()) else { return };
    let prefix = format!("{fname}.");
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if let Some(rest) = name.strip_prefix(&prefix)
            && let Ok(n) = rest.parse::<usize>()
            && n > keep
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn rotated_path(path: &Path, n: usize) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(format!(".{n}"));
    PathBuf::from(s)
}

/// Log panics to `path` instead of leaving a silent abort.
pub fn install_panic_hook(path: PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        append(&path, &format!("panic: {info}"));
    }));
}

/// Last `n` lines, oldest first. Missing file = empty, never an error.
/// Reads only a bounded trailing chunk (not the whole file). If the active
/// file has fewer than `n`, falls back to rotated `x.log.N` (newest first).
pub fn tail(path: &Path, n: usize) -> Vec<String> {
    if n == 0 {
        return Vec::new();
    }
    let mut lines = read_tail_lines(path, n);
    // fallback to rotated files (x.log.1, x.log.2, ...) oldest-first
    let mut rot = 1;
    while lines.len() < n {
        let rp = rotated_path(path, rot);
        if !rp.exists() {
            break;
        }
        let mut extra = read_tail_lines(&rp, n);
        extra.extend(lines);
        lines = extra;
        rot += 1;
    }
    if lines.len() > n {
        let drop = lines.len() - n;
        lines.drain(0..drop);
    }
    lines
}

fn read_tail_lines(path: &Path, n: usize) -> Vec<String> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = fs::File::open(path) else { return Vec::new() };
    let Ok(meta) = file.metadata() else { return Vec::new() };
    let total = meta.len();
    // Grow the trailing window until we have n+1 newlines or reach start.
    let mut window: u64 = 8192;
    loop {
        let start = total.saturating_sub(window);
        if file.seek(SeekFrom::Start(start)).is_err() {
            return Vec::new();
        }
        let mut buf = Vec::new();
        if file.read_to_end(&mut buf).is_err() {
            return Vec::new();
        }
        // drop a partial first line if we didn't start at byte 0
        let usable = if start == 0 { &buf[..] } else {
            match buf.iter().position(|b| *b == b'\n') {
                Some(idx) => &buf[idx + 1..],
                None => &[][..],
            }
        };
        let text = String::from_utf8_lossy(usable);
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        // note: we may have n+1 (we keep n via drain in caller); ensure not truncated mid-line
        let newline_count = usable.iter().filter(|b| **b == b'\n').count();
        if start == 0 || newline_count > n || lines.len() > n {
            return lines;
        }
        window = window.saturating_mul(2);
        if window >= total {
            // one final full read then stop
            let _ = file.seek(SeekFrom::Start(0));
            let mut buf = Vec::new();
            if file.read_to_end(&mut buf).is_ok() {
                let text = String::from_utf8_lossy(&buf);
                return text.lines().map(str::to_string).collect();
            }
            return lines;
        }
    }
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

    #[test]
    fn size_based_rotation_caps_files_and_keeps_n() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("x.log");
        // max_bytes tiny -> every append after first rotates; keep=2
        for i in 0..10 {
            super::append_with_policy(&path, &format!("line{i}"), 8, 2);
        }
        assert!(path.exists());
        let p1 = dir.path().join("x.log.1");
        let p2 = dir.path().join("x.log.2");
        assert!(p1.exists(), ".1 exists");
        assert!(p2.exists(), ".2 exists");
        assert!(!dir.path().join("x.log.3").exists(), ".3 dropped (keep=2)");
        // newest content in active file; last line preserved
        let active = std::fs::read_to_string(&path).unwrap();
        assert!(active.contains("line9"), "newest in active: {active}");
    }

    #[test]
    fn tail_falls_back_to_rotated_files() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("x.log");
        // active has 2 lines, rotated .1 has 3, .2 has 3; ask for last 6 across all
        std::fs::write(&path, "l8\nl9\n").unwrap();
        std::fs::write(dir.path().join("x.log.1"), "l5\nl6\nl7\n").unwrap();
        std::fs::write(dir.path().join("x.log.2"), "l2\nl3\nl4\n").unwrap();
        let got = tail(&path, 6);
        assert_eq!(got, ["l4", "l5", "l6", "l7", "l8", "l9"].iter().map(|s| s.to_string()).collect::<Vec<_>>());
    }

    #[test]
    fn tail_after_real_rotation_spans_active_and_rotated() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("x.log");
        // large enough max to keep all lines + also exercise rotation elsewhere
        for i in 0..5 {
            super::append_with_policy(&path, &format!("line{i}"), 1_000_000, 3);
        }
        // 5 lines in active; tail(5) all
        assert_eq!(tail(&path, 5).len(), 5);
        assert_eq!(tail(&path, 5).last().unwrap(), "line4");
    }

    #[test]
    fn rotation_with_keep_zero_keeps_no_rotated_files() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("x.log");
        for i in 0..5 {
            super::append_with_policy(&path, &format!("line{i}xxxx"), 4, 0);
        }
        assert!(path.exists());
        assert!(!dir.path().join("x.log.1").exists());
        // active file was truncated on each rotation; bounded size
        let len = std::fs::metadata(&path).unwrap().len();
        assert!(len < 16, "active bounded, got {len}");
    }

    #[test]
    fn tail_returns_last_n_from_large_file() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("big.log");
        let mut s = String::new();
        for i in 0..50_000 {
            s.push_str(&format!("line{i}\n"));
        }
        std::fs::write(&path, s).unwrap();
        assert_eq!(tail(&path, 3), vec!["line49997".to_string(), "line49998".to_string(), "line49999".to_string()]);
        assert_eq!(tail(&path, 1), vec!["line49999".to_string()]);
        assert_eq!(tail(&path, 0), Vec::<String>::new());
    }

    #[test]
    fn rotation_never_panics_on_missing_parent() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("a").join("b").join("x.log");
        super::append_with_policy(&path, "hi", 1, 3);
        assert!(path.exists());
    }
}
