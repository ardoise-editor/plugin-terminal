//! The script editor beside the terminals: one text shared by all of them,
//! kept in the data folder, and what of it is sent to the terminal in front.

use std::path::Path;

use ardoise_plugin::protocol::TextPosition;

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

/// What Run sends: the selection, else the block of lines around the cursor
/// (up to the blank lines on each side of it).
pub fn pick(text: &str, cursor: TextPosition, anchor: Option<TextPosition>) -> String {
    if let Some(anchor) = anchor.filter(|a| *a != cursor) {
        let (a, b) = (offset(text, anchor), offset(text, cursor));
        return text[a.min(b)..a.max(b)].to_string();
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let blank = |i: usize| lines[i].trim().is_empty();
    let at = cursor.line.min(lines.len() - 1);
    if blank(at) {
        return String::new();
    }
    let mut first = at;
    while first > 0 && !blank(first - 1) {
        first -= 1;
    }
    let mut last = at;
    while last + 1 < lines.len() && !blank(last + 1) {
        last += 1;
    }
    lines[first..=last].join("\n")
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
        // On a blank line: nothing.
        assert_eq!(pick(text, at(2, 0), None), "");
        assert_eq!(pick("", at(0, 0), None), "");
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
}
