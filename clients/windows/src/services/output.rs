//! What the brain and Ollama print: the last lines in memory, for an error
//! and for the report, and Ollama's in a log file that does not grow.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

/// Lines kept in memory, and how much of one line.
const KEEP_LINES: usize = 200;
const KEEP_BYTES: usize = 1000;

/// The last lines a program printed, shared with the thread that reads them.
#[derive(Clone, Default)]
pub struct Tail(Arc<Mutex<VecDeque<String>>>);

impl Tail {
    pub fn push(&self, line: &str) {
        let mut lines = self.lock();
        if lines.len() == KEEP_LINES {
            lines.pop_front();
        }
        lines.push_back(line.to_string());
    }

    pub fn lines(&self) -> Vec<String> {
        self.lock().iter().cloned().collect()
    }

    /// Whether a line starts with `words`.
    pub fn said(&self, words: &str) -> bool {
        self.lock().iter().any(|l| l.starts_with(words))
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<String>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Reads `output` to its end on a thread of its own, so the program never
/// waits for a reader, and gives every line to `each`. None: no thread, the
/// computer is out of memory.
pub fn follow(
    output: impl Read + Send + 'static,
    mut each: impl FnMut(&str) + Send + 'static,
) -> Option<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("program-output".into())
        .spawn(move || lines(output, &mut each))
        .ok()
}

fn lines(mut output: impl Read, each: &mut dyn FnMut(&str)) {
    let mut chunk = [0u8; 4096];
    let mut line: Vec<u8> = Vec::new();
    loop {
        let n = match output.read(&mut chunk) {
            Ok(n) if n > 0 => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            _ => break,
        };
        for part in chunk[..n].split_inclusive(|b| *b == b'\n') {
            // The start of a line that never ends is enough of it.
            let room = KEEP_BYTES.saturating_sub(line.len());
            line.extend_from_slice(&part[..part.len().min(room)]);
            if part.ends_with(b"\n") {
                each(String::from_utf8_lossy(&line).trim_end());
                line.clear();
            }
        }
    }
    if !line.is_empty() {
        each(String::from_utf8_lossy(&line).trim_end());
    }
}

/// A log file of limited size: the full one becomes `NAME.1.log` in place of
/// the one before it. A disk that takes no more is no reason to stop anything.
pub struct LogFile {
    path: PathBuf,
    file: Option<File>,
    size: u64,
    most: u64,
}

impl LogFile {
    /// Goes on in `path`, at most `most` bytes in it.
    pub fn open(path: &Path, most: u64) -> LogFile {
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let file = OpenOptions::new().create(true).append(true).open(path).ok();
        let size = file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
        LogFile {
            path: path.to_path_buf(),
            file,
            size,
            most,
        }
    }

    pub fn write(&mut self, line: &str) {
        if self.size > 0 && self.size + line.len() as u64 + 1 > self.most {
            self.file = None; // closed first: an open file cannot be renamed
            let _ = std::fs::rename(&self.path, self.path.with_extension("1.log"));
            self.file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&self.path)
                .ok();
            self.size = 0;
        }
        if let Some(file) = &mut self.file
            && writeln!(file, "{line}").is_ok()
        {
            self.size += line.len() as u64 + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_come_whole_and_a_huge_one_is_cut() {
        let tail = Tail::default();
        let long = "x".repeat(5000);
        let text = format!("first\r\nünï\n{long}\n\nlast without an end");
        let into = tail.clone();
        follow(std::io::Cursor::new(text.into_bytes()), move |l| into.push(l))
            .unwrap()
            .join()
            .unwrap();
        let lines = tail.lines();
        assert_eq!((lines[0].as_str(), lines[1].as_str()), ("first", "ünï"));
        assert_eq!(lines[2].len(), KEEP_BYTES);
        assert_eq!(lines[3..], ["", "last without an end"]);
        assert!(tail.said("last") && !tail.said("without"));
        for i in 0..500 {
            tail.push(&i.to_string());
        }
        assert_eq!(tail.lines().len(), KEEP_LINES);
        assert_eq!(tail.lines().last().unwrap(), "499");
    }

    #[test]
    fn the_log_keeps_two_files_of_limited_size() {
        let folder = std::env::temp_dir().join(format!("freefall-log-{}", std::process::id()));
        let path = folder.join("logs").join("ollama.log");
        let mut log = LogFile::open(&path, 100);
        for i in 0..30 {
            log.write(&format!("line number {i}"));
        }
        drop(log);
        // A new start goes on in the same file.
        LogFile::open(&path, 100).write("after a restart");
        let now = std::fs::read_to_string(&path).unwrap();
        let before = std::fs::read_to_string(path.with_extension("1.log")).unwrap();
        assert!(now.ends_with("after a restart\n") && now.len() <= 100, "{now}");
        assert!(before.len() <= 100 && before.contains("line number 2"), "{before}");
        assert_eq!(std::fs::read_dir(folder.join("logs")).unwrap().count(), 2);
        std::fs::remove_dir_all(folder).unwrap();
        // A folder that cannot be made: nothing is written, nothing fails.
        LogFile::open(Path::new("/\0/ollama.log"), 100).write("lost");
    }
}
