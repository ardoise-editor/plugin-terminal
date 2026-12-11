//! The script editor beside the terminals: one text shared by all of them,
//! kept in the data folder, and what of it is sent to the terminal in front.

use std::path::Path;

use ardoise_plugin::protocol::TextPosition;
use serde::{Deserialize, Serialize};

/// Where the text is kept.
const FILE: &str = "scratch.sh";

pub fn load(data_dir: &Path) -> String {
    std::fs::read_to_string(data_dir.join(FILE)).unwrap_or_default()
}

pub fn save(data_dir: &Path, text: &str) {
    if data_dir.as_os_str().is_empty() {
        return;
    }
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::write(data_dir.join(FILE), text);
}

/// The byte offset of a line and a column (in characters), clamped to the
/// text.
fn offset(text: &str, at: TextPosition) -> usize {
    let mut start = 0;
    for (n, line) in text.split('\n').enumerate() {
        if n == at.line {
            let column = line
                .char_indices()
                .nth(at.column)
                .map_or(line.len(), |(i, _)| i);
            return start + column;
        }
        start += line.len() + 1;
    }
    text.len()
}

/// The lines (from 0, both ends in) of each block of the text: the lines
/// between blank ones. The editor frames the one the cursor is in.
pub fn blocks(text: &str) -> Vec<[usize; 2]> {
    let mut out: Vec<[usize; 2]> = Vec::new();
    let mut first = None;
    let mut last = 0;
    for (n, line) in text.split('\n').enumerate() {
        if line.trim().is_empty() {
            if let Some(start) = first.take() {
                out.push([start, last]);
            }
        } else {
            first.get_or_insert(n);
            last = n;
        }
    }
    if let Some(start) = first {
        out.push([start, last]);
    }
    out
}

/// What is selected, if something is.
pub fn selection(text: &str, cursor: TextPosition, anchor: Option<TextPosition>) -> Option<String> {
    let anchor = anchor.filter(|a| *a != cursor)?;
    let (a, b) = (offset(text, anchor), offset(text, cursor));
    Some(text[a.min(b)..a.max(b)].to_string())
}

/// What Run sends: the selection, else the block the editor frames: the one
/// the cursor is in, else the next one, else the last.
pub fn pick(text: &str, cursor: TextPosition, anchor: Option<TextPosition>) -> String {
    if let Some(selected) = selection(text, cursor, anchor) {
        return selected;
    }
    let blocks = blocks(text);
    let Some([first, last]) = blocks
        .iter()
        .find(|[_, last]| cursor.line <= *last)
        .or(blocks.last())
        .copied()
    else {
        return String::new();
    };
    text.split('\n')
        .skip(first)
        .take(last - first + 1)
        .collect::<Vec<_>>()
        .join("\n")
}

/// How many runs the history keeps.
pub const HISTORY: usize = 100;

/// A script kept under a name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub name: String,
    pub text: String,
}

/// What was run: the text, in which terminal, and when (seconds since the
/// epoch).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    pub text: String,
    pub terminal: String,
    pub at: u64,
}

fn read<T: for<'de> Deserialize<'de>>(dir: &Path, file: &str) -> Vec<T> {
    std::fs::read_to_string(dir.join(file))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn write<T: Serialize>(dir: &Path, file: &str, items: &[T]) {
    if dir.as_os_str().is_empty() {
        return;
    }
    let _ = std::fs::create_dir_all(dir);
    if let Ok(text) = serde_json::to_string_pretty(items) {
        let _ = std::fs::write(dir.join(file), text);
    }
}

pub fn load_saved(dir: &Path) -> Vec<Saved> {
    read(dir, "scratch-saved.json")
}

pub fn save_saved(dir: &Path, items: &[Saved]) {
    write(dir, "scratch-saved.json", items);
}

pub fn load_history(dir: &Path) -> Vec<Ran> {
    let mut items: Vec<Ran> = read(dir, "scratch-history.json");
    items.truncate(HISTORY);
    items
}

pub fn save_history(dir: &Path, items: &[Ran]) {
    write(dir, "scratch-history.json", items);
}

/// Puts a run at the head of the history (the newest first); the same text
/// run again only moves up.
pub fn record(history: &mut Vec<Ran>, ran: Ran) {
    history.retain(|r| r.text != ran.text);
    history.insert(0, ran);
    history.truncate(HISTORY);
}

/// The text with `block` added at its end, as a block of its own, and the
/// line it starts on.
pub fn append(text: &str, block: &str) -> (String, usize) {
    let block = block.trim_matches('\n');
    let kept = text.trim_end_matches('\n');
    if kept.is_empty() {
        return (format!("{block}\n"), 0);
    }
    let line = kept.matches('\n').count() + 2;
    (format!("{kept}\n\n{block}\n"), line)
}

/// A name to offer for a script: its first line, short.
pub fn default_name(text: &str) -> String {
    let first = text.lines().map(str::trim).find(|l| !l.is_empty());
    let first = first.unwrap_or_default();
    let mut name: String = first.chars().take(40).collect();
    if first.chars().count() > 40 {
        name.push('…');
    }
    name
}

/// How long ago, short: `3 min`, `2 h`, `4 j`.
pub fn ago(now: u64, at: u64, french: bool) -> String {
    let secs = now.saturating_sub(at);
    match secs {
        0..=59 => (if french { "à l'instant" } else { "just now" }).to_string(),
        60..=3599 => format!("{} min", secs / 60),
        3600..=86399 => format!("{} h", secs / 3600),
        _ => format!("{} {}", secs / 86400, if french { "j" } else { "d" }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: usize, column: usize) -> TextPosition {
        TextPosition { line, column }
    }

    #[test]
    fn run_sends_the_block_around_the_cursor() {
        let text = "cd /tmp\nls\n\necho a\necho b\n\npwd";
        assert_eq!(pick(text, at(1, 1), None), "cd /tmp\nls");
        assert_eq!(pick(text, at(4, 0), None), "echo a\necho b");
        assert_eq!(pick(text, at(6, 2), None), "pwd");
        // On a blank line: the next block; past the last one, the last.
        assert_eq!(pick(text, at(2, 0), None), "echo a\necho b");
        assert_eq!(pick(text, at(9, 0), None), "pwd");
        assert_eq!(pick("", at(0, 0), None), "");
        assert_eq!(blocks(text), vec![[0, 1], [3, 4], [6, 6]]);
        assert_eq!(blocks("\n\na\n\n\nb\nc\n"), vec![[2, 2], [5, 6]]);
    }

    #[test]
    fn run_sends_the_selection_when_there_is_one() {
        let text = "echo é1\necho 2\necho 3";
        // From the middle of the first line to the end of the second, in
        // either direction; é counts as one character.
        assert_eq!(pick(text, at(1, 6), Some(at(0, 5))), "é1\necho 2");
        assert_eq!(pick(text, at(0, 5), Some(at(1, 6))), "é1\necho 2");
        // An anchor on the cursor selects nothing: the block is sent.
        assert_eq!(pick(text, at(1, 2), Some(at(1, 2))), text);
    }

    #[test]
    fn the_text_is_kept_in_the_data_folder() {
        let dir = std::env::temp_dir().join(format!("ardoise-scratch-{}", std::process::id()));
        save(&dir, "ls -la\n");
        assert_eq!(load(&dir), "ls -la\n");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load(&dir), "");
    }

    #[test]
    fn saved_scripts_and_the_history_are_kept() {
        let dir = std::env::temp_dir().join(format!("ardoise-store-{}", std::process::id()));
        let saved = vec![Saved {
            name: "deploy".into(),
            text: "make\nmake install".into(),
        }];
        save_saved(&dir, &saved);
        assert_eq!(load_saved(&dir), saved);
        let mut history = Vec::new();
        for (i, text) in ["a", "b", "a"].into_iter().enumerate() {
            record(
                &mut history,
                Ran {
                    text: text.into(),
                    terminal: "t".into(),
                    at: i as u64,
                },
            );
        }
        // Newest first, the repeated one only moved up.
        let texts: Vec<_> = history.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["a", "b"]);
        save_history(&dir, &history);
        assert_eq!(load_history(&dir), history);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(load_saved(&dir).is_empty() && load_history(&dir).is_empty());
        for n in 0..HISTORY + 5 {
            record(
                &mut history,
                Ran {
                    text: n.to_string(),
                    terminal: String::new(),
                    at: 0,
                },
            );
        }
        assert_eq!(history.len(), HISTORY);
    }

    #[test]
    fn a_script_is_added_as_a_block_of_its_own() {
        assert_eq!(append("", "ls\n"), ("ls\n".to_string(), 0));
        assert_eq!(append("pwd\n\n\n", "ls"), ("pwd\n\nls\n".to_string(), 2));
        assert_eq!(append("a\nb", "c"), ("a\nb\n\nc\n".to_string(), 3));
        assert_eq!(default_name("\n  echo hi \nmore"), "echo hi");
        assert_eq!(
            default_name(&"x".repeat(50)),
            format!("{}…", "x".repeat(40))
        );
    }

    #[test]
    fn the_age_of_a_run_is_short() {
        assert_eq!(ago(100, 90, false), "just now");
        assert_eq!(ago(1000, 100, true), "15 min");
        assert_eq!(ago(10_000, 100, false), "2 h");
        assert_eq!(ago(300_000, 0, true), "3 j");
    }
}
