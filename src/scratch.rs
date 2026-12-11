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
}
