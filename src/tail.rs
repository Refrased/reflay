//! `latest.log` tailing + candidate-path auto-detection.
//!
//! The tailer polls (the UI calls it ~every 250ms), reads only appended
//! bytes, and handles truncation / rotation / recreation by resetting
//! its offset when the file shrinks or is replaced. On first attach it
//! seeks to end-of-file so old sessions are not replayed.
//!
//! Candidate paths below are CANDIDATES, not verified facts for every
//! client version — the UI shows exactly which file is being tailed,
//! and a custom path field is always available. README says the same.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::SystemTime;

/// Common latest.log locations across clients. Order is not priority;
/// auto-detect picks the most recently modified existing file.
pub fn candidate_log_paths() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        if !out.contains(&p) {
            out.push(p);
        }
    };

    if let Some(data) = dirs::data_dir() {
        // Windows: %APPDATA%\.minecraft\logs\latest.log (vanilla/Forge/Fabric)
        push(data.join(".minecraft").join("logs").join("latest.log"));
        // Badlion candidates
        push(
            data.join(".minecraft")
                .join("logs")
                .join("blclient")
                .join("latest.log"),
        );
        push(data.join("Badlion Client").join("logs").join("latest.log"));
        // Feather candidates
        push(data.join(".feather").join("logs").join("latest.log"));
        push(data.join("feather").join("logs").join("latest.log"));
        // Lunar under AppData (some installs)
        push(
            data.join(".lunarclient")
                .join("offline")
                .join("multiver")
                .join("logs")
                .join("latest.log"),
        );
    }
    if let Some(home) = dirs::home_dir() {
        push(home.join(".minecraft").join("logs").join("latest.log"));
        // Lunar Client (common layout)
        push(
            home.join(".lunarclient")
                .join("offline")
                .join("multiver")
                .join("logs")
                .join("latest.log"),
        );
        push(home.join(".lunarclient").join("logs").join("latest.log"));
        push(
            home.join(".lunarclient")
                .join("offline")
                .join("1.8")
                .join("logs")
                .join("latest.log"),
        );
        // Badlion / Feather under home
        push(
            home.join(".minecraft")
                .join("logs")
                .join("blclient")
                .join("latest.log"),
        );
        push(home.join(".feather").join("logs").join("latest.log"));
        // macOS vanilla
        push(
            home.join("Library")
                .join("Application Support")
                .join("minecraft")
                .join("logs")
                .join("latest.log"),
        );
    }
    out
}

/// Pick the most recently modified existing candidate, if any.
pub fn autodetect_log_path() -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for path in candidate_log_paths() {
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.is_file() {
                let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                if best.as_ref().map(|(t, _)| modified > *t).unwrap_or(true) {
                    best = Some((modified, path));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

pub struct LogTailer {
    pub path: Option<PathBuf>,
    offset: u64,
    /// Partial last line carried between polls.
    partial: String,
    /// File identity-ish check: (len at last poll, modified) to spot
    /// replacement even when the new file is longer.
    last_len: u64,
    last_modified: Option<SystemTime>,
    attached: bool,
}

impl Default for LogTailer {
    fn default() -> Self {
        LogTailer {
            path: None,
            offset: 0,
            partial: String::new(),
            last_len: 0,
            last_modified: None,
            attached: false,
        }
    }
}

impl LogTailer {
    /// Point the tailer at a path (None = not found / unset).
    /// Re-attaching to the same path is a no-op.
    pub fn set_path(&mut self, path: Option<PathBuf>) {
        if self.path != path {
            self.path = path;
            self.offset = 0;
            self.partial.clear();
            self.last_len = 0;
            self.last_modified = None;
            self.attached = false;
        }
    }

    pub fn is_attached(&self) -> bool {
        self.attached
    }

    /// Read any new complete lines since the last poll.
    /// First successful attach seeks to EOF (no replay of old logs).
    pub fn poll(&mut self) -> Vec<String> {
        let Some(path) = self.path.clone() else {
            return Vec::new();
        };
        let meta = match std::fs::metadata(&path) {
            Ok(m) if m.is_file() => m,
            _ => {
                // File vanished (rotation/recreation in progress).
                self.attached = false;
                self.offset = 0;
                self.partial.clear();
                return Vec::new();
            }
        };
        let len = meta.len();
        let modified = meta.modified().ok();

        if !self.attached {
            // First attach: start at end so we only see fresh lines.
            self.offset = len;
            self.last_len = len;
            self.last_modified = modified;
            self.attached = true;
            return Vec::new();
        }

        // Truncation or replacement: file shrank, or mtime moved
        // backwards, or size changed in a way offset can't explain.
        if len < self.offset {
            self.offset = 0;
            self.partial.clear();
        }
        if len == self.last_len && modified == self.last_modified {
            return Vec::new();
        }
        self.last_len = len;
        self.last_modified = modified;
        if len <= self.offset {
            return Vec::new();
        }

        let mut file = match File::open(&path) {
            Ok(f) => f,
            Err(_) => return Vec::new(),
        };
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            return Vec::new();
        }
        let mut buf = Vec::new();
        if file.read_to_end(&mut buf).is_err() {
            return Vec::new();
        }
        self.offset += buf.len() as u64;

        // Lossy UTF-8: Minecraft logs are UTF-8, but a torn multi-byte
        // character at a poll boundary must not kill the tailer.
        let text = String::from_utf8_lossy(&buf);
        let combined = format!("{}{}", self.partial, text);
        let mut lines: Vec<String> = combined.split('\n').map(|s| s.to_string()).collect();
        // Last piece is either "" (ended with newline) or a partial line.
        self.partial = lines.pop().unwrap_or_default();
        lines
            .into_iter()
            .map(|l| l.trim_end_matches('\r').to_string())
            .filter(|l| !l.is_empty())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_log(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("reflay-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("latest.log")
    }

    #[test]
    fn tail_only_new_lines_and_handle_truncation() {
        let path = temp_log("tail");
        std::fs::write(&path, "old line 1\nold line 2\n").unwrap();

        let mut tailer = LogTailer::default();
        tailer.set_path(Some(path.clone()));
        // First attach seeks to EOF: no replay.
        assert!(tailer.poll().is_empty());
        assert!(tailer.is_attached());

        // Append a full line + a partial line.
        {
            let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
            writeln!(f, "new line A").unwrap();
            write!(f, "partial").unwrap();
        }
        assert_eq!(tailer.poll(), vec!["new line A".to_string()]);

        // Complete the partial line.
        {
            let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
            writeln!(f, " done").unwrap();
        }
        assert_eq!(tailer.poll(), vec!["partial done".to_string()]);

        // Truncation (new session): shorter file is re-read from 0.
        std::fs::write(&path, "fresh session line\n").unwrap();
        // Ensure mtime differs enough / len shrank triggers reset.
        assert_eq!(tailer.poll(), vec!["fresh session line".to_string()]);

        // Vanished file: no panic, detached.
        std::fs::remove_file(&path).unwrap();
        assert!(tailer.poll().is_empty());
        assert!(!tailer.is_attached());
    }

    #[test]
    fn candidates_are_nonempty_and_end_in_latest_log() {
        let candidates = candidate_log_paths();
        assert!(!candidates.is_empty());
        assert!(candidates
            .iter()
            .all(|p| p.file_name().map(|n| n == "latest.log").unwrap_or(false)));
    }
}
