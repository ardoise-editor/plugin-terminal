//! The whole of what a terminal printed, history included, with its lines
//! numbered for good: reading them, putting the wrapped ones back together,
//! searching them and taking a selection out.

use ardoise_plugin::ui::ScreenMark;

/// What the parser tells besides the screen.
#[derive(Debug, Default)]
pub struct Events {
    /// How many lines left the history for good (it is full).
    pub dropped: u64,
    /// The bell rang.
    pub bell: bool,
}

impl vt100::Callbacks for Events {
    fn on_scroll(&mut self, _: vt100::capture::RowContents<'_>, alternate_screen: bool) {
        if !alternate_screen {
            self.dropped += 1;
        }
    }

    fn audible_bell(&mut self, _: &mut vt100::Screen) {
        self.bell = true;
    }
}

pub type Parser = vt100::Parser<Events>;

/// A cell: the number of its line, and its column.
pub type Cell = (u64, u16);

/// The number of the first visible line.
pub fn top(parser: &Parser) -> u64 {
    let dropped = parser.callbacks().dropped;
    let screen = parser.screen();
    dropped + history_len(screen) as u64 - screen.scrollback() as u64
}

/// The lines gone above the screen that are still there.
fn history_len(screen: &vt100::Screen) -> usize {
    screen.scrollback_len()
}

/// One line: its characters with the column of each (the second column of a
/// wide one has none), and whether it goes on in the next one.
#[derive(Debug, Clone, Default)]
pub struct Line {
    pub cells: Vec<(char, u16)>,
    pub wrapped: bool,
}

fn visible_line(screen: &vt100::Screen, row: u16) -> Line {
    let cols = screen.size().1.get();
    let mut cells = Vec::with_capacity(cols as usize);
    for col in 0..cols {
        let Some(cell) = screen.cell(row, col) else {
            continue;
        };
        if cell.is_wide_continuation() {
            continue;
        }
        let text = cell.contents();
        if text.is_empty() {
            cells.push((' ', col));
        } else {
            cells.extend(text.chars().map(|c| (c, col)));
        }
    }
    Line {
        cells,
        wrapped: screen.row_wrapped(row),
    }
}

/// Every line there is, the oldest first, with the number of the first one.
/// The view is left where it was.
pub fn lines(parser: &mut Parser) -> (u64, Vec<Line>) {
    let first = parser.callbacks().dropped;
    let screen = parser.screen_mut();
    let rows = screen.size().0.get() as usize;
    let shown = screen.scrollback();
    let history = history_len(screen);
    let mut out = Vec::with_capacity(history + rows);
    let mut offset = history;
    loop {
        screen.set_scrollback(offset);
        // The first lines of each view, then the whole of the live screen.
        let take = if offset == 0 { rows } else { rows.min(offset) };
        out.extend((0..take).map(|row| visible_line(screen, row as u16)));
        if offset == 0 {
            break;
        }
        offset -= take;
    }
    screen.set_scrollback(shown);
    (first, out)
}

/// The text of the cells from `from` to `to` (both included) of the lines
/// numbered from `first`. A wrapped line stays one line; the blanks that end
/// the others go.
pub fn text_of(first: u64, lines: &[Line], from: Cell, to: Cell) -> String {
    let (from, to) = if from <= to { (from, to) } else { (to, from) };
    let mut out = String::new();
    let last = first + lines.len().saturating_sub(1) as u64;
    if lines.is_empty() || from.0 > last || to.0 < first {
        return out;
    }
    for number in from.0.max(first)..=to.0.min(last) {
        let line = &lines[(number - first) as usize];
        let part: String = line
            .cells
            .iter()
            .filter(|(_, col)| {
                (number > from.0 || *col >= from.1) && (number < to.0 || *col <= to.1)
            })
            .map(|(c, _)| *c)
            .collect();
        let ends = number == to.0.min(last);
        if line.wrapped && !ends {
            out.push_str(&part);
        } else {
            out.push_str(part.trim_end());
            if !ends {
                out.push('\n');
            }
        }
    }
    out
}

/// The whole text, without the blank lines at its end.
pub fn all_text(first: u64, lines: &[Line]) -> String {
    let end = (first + lines.len() as u64, 0);
    text_of(first, lines, (first, 0), end)
        .trim_end()
        .to_string()
}

/// How a search reads its query.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    pub case: bool,
    pub word: bool,
    pub regex: bool,
}

/// The pattern of a query; `None` for an empty one, an error for a regular
/// expression that is not one.
pub fn pattern(query: &str, options: Options) -> Result<Option<regex::Regex>, ()> {
    if query.is_empty() {
        return Ok(None);
    }
    let mut source = if options.regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    if options.word {
        // Half boundaries: a query that starts or ends with a sign is still
        // found as a whole.
        source = format!(r"\b{{start-half}}(?:{source})\b{{end-half}}");
    }
    regex::RegexBuilder::new(&source)
        .case_insensitive(!options.case)
        .size_limit(1 << 20)
        .build()
        .map(Some)
        .map_err(|_| ())
}

/// A place found: its first and last cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub from: Cell,
    pub to: Cell,
}

/// Every place `pattern` matches, the oldest first, across the wraps of the
/// long lines.
pub fn places(first: u64, lines: &[Line], pattern: &regex::Regex) -> Vec<Place> {
    let mut found = Vec::new();
    let mut text = String::new();
    // For each character of `text`, where its bytes start and its cell.
    let mut cells: Vec<(usize, Cell)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let number = first + i as u64;
        for (c, col) in &line.cells {
            cells.push((text.len(), (number, *col)));
            text.push(*c);
        }
        if line.wrapped && i + 1 < lines.len() {
            continue;
        }
        // The blanks that end a line are not part of it.
        let kept = text.trim_end().len();
        for m in pattern.find_iter(&text[..kept]) {
            if m.is_empty() {
                continue;
            }
            let cell = |byte: usize| {
                let at = cells.partition_point(|(start, _)| *start <= byte);
                cells[at.saturating_sub(1)].1
            };
            found.push(Place {
                from: cell(m.start()),
                to: cell(m.end() - 1),
            });
        }
        text.clear();
        cells.clear();
    }
    found
}

/// The marks of `places` on the `rows` lines shown from line `top`.
pub fn marks(
    places: &[Place],
    current: Option<Place>,
    top: u64,
    rows: u16,
    cols: u16,
) -> Vec<ScreenMark> {
    let bottom = top + u64::from(rows.saturating_sub(1));
    // They come in order: those before the view are skipped at once.
    let start = places.partition_point(|p| p.to.0 < top);
    let mut out = Vec::new();
    for place in places[start..].iter().take_while(|p| p.from.0 <= bottom) {
        for number in place.from.0.max(top)..=place.to.0.min(bottom) {
            out.push(ScreenMark {
                row: (number - top) as u16,
                start: if number == place.from.0 {
                    place.from.1
                } else {
                    0
                },
                end: if number == place.to.0 {
                    place.to.1 + 1
                } else {
                    cols
                },
                current: current == Some(*place),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn parser(rows: u16, cols: u16, history: usize, bytes: &[u8]) -> Parser {
        let n = |v: u16| std::num::NonZeroU16::new(v).unwrap();
        let mut parser = Parser::new_with_callbacks(n(rows), n(cols), history, Events::default());
        parser.process(bytes);
        parser
    }

    fn numbered(count: usize) -> Vec<u8> {
        (1..=count)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\r\n")
            .into_bytes()
    }

    #[test]
    fn a_line_keeps_its_number_as_the_text_moves_and_as_the_history_fills() {
        let mut p = parser(3, 20, 4, &numbered(3));
        assert_eq!(top(&p), 0);
        for i in 4..=20 {
            p.process(format!("\r\nline {i}").as_bytes());
            // Line `i` is always numbered `i - 1`.
            assert_eq!(top(&p), i - 3, "after line {i}");
        }
        let (first, all) = lines(&mut p);
        assert_eq!((first, all.len()), (13, 7), "4 of history and the screen");
        assert_eq!(text_of(first, &all, (14, 0), (15, 19)), "line 15\nline 16");
        // What left the history is not there any more.
        assert_eq!(text_of(first, &all, (0, 0), (2, 3)), "");
        p.screen_mut().set_scrollback(2);
        assert_eq!(top(&p), 15);
        let _ = lines(&mut p);
        assert_eq!(p.screen().scrollback(), 2, "the view does not move");
    }

    #[test]
    fn a_wrapped_line_is_one_line_to_copy_and_to_search() {
        let mut p = parser(5, 10, 100, b"AAAAAAAAAABBBBBBBBBBCC\r\nnext  ");
        let (first, all) = lines(&mut p);
        assert_eq!(all_text(first, &all), "AAAAAAAAAABBBBBBBBBBCC\nnext");
        assert_eq!(
            text_of(first, &all, (0, 8), (1, 1)),
            "AABB",
            "across the wrap"
        );
        let found = places(
            first,
            &all,
            &pattern("aabb", Options::default()).unwrap().unwrap(),
        );
        assert_eq!(
            found,
            [Place {
                from: (0, 8),
                to: (1, 1)
            }]
        );
        let marks = marks(&found, Some(found[0]), 0, 5, 10);
        assert_eq!(
            marks
                .iter()
                .map(|m| (m.row, m.start, m.end, m.current))
                .collect::<Vec<_>>(),
            [(0, 8, 10, true), (1, 0, 2, true)]
        );
    }

    #[test]
    fn a_search_may_mind_the_case_take_whole_words_or_a_regular_expression() {
        let mut p = parser(3, 40, 10, "Cat cat concat 日cat -x a-x".as_bytes());
        let (first, all) = lines(&mut p);
        let count = |query: &str, case, word, regex| {
            let options = Options { case, word, regex };
            places(first, &all, &pattern(query, options).unwrap().unwrap()).len()
        };
        assert_eq!(count("cat", false, false, false), 4);
        assert_eq!(count("cat", true, false, false), 3);
        assert_eq!(count("cat", false, true, false), 2);
        assert_eq!(count("-x", false, true, false), 1);
        assert_eq!(count("c.t", false, false, false), 0);
        assert_eq!(count("c.t", false, false, true), 4);
        // A wide character takes two columns.
        let found = places(
            first,
            &all,
            &pattern("日cat", Options::default()).unwrap().unwrap(),
        );
        assert_eq!(found[0].to.1 - found[0].from.1, 4);
        let regex = Options {
            regex: true,
            ..Options::default()
        };
        assert!(pattern("(", regex).is_err());
        assert!(pattern("", regex).unwrap().is_none());
    }
}
