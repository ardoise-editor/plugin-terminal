//! The terminals of the panel: their tabs, the search, the selection of
//! each, and what happens to them while they are out of view.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ardoise_plugin::ui::ScreenSelection;

use crate::buffer::{self, Cell, Options, Place};
use crate::scratch::{Ran, Saved};
use crate::session::Session;
use crate::settings::Settings;
use crate::text::t;

/// A command that ran this long is told of when it ends out of view.
pub const LONG: Duration = Duration::from_secs(10);
/// While a shell prints, the history is not searched again more often.
const RESCAN: Duration = Duration::from_millis(300);

pub struct Tab {
    pub id: u64,
    /// The name the user gave it.
    pub name: Option<String>,
    pub session: Arc<Session>,
    /// Something was printed, or the bell rang, since it was last looked at.
    pub activity: bool,
    printed: u64,
    /// The program in front of the shell, and since when.
    running: Option<(String, Instant)>,
    /// How the shell ended, when it did and the tab stays.
    pub ended: Option<u32>,
    pub selection: Option<ScreenSelection>,
    /// What the tab says.
    pub title: String,
}

/// What the search stands on.
#[derive(Debug, Default)]
pub struct Search {
    pub query: String,
    pub options: Options,
    pub places: Vec<Place>,
    pub current: Option<Place>,
    /// The expression is not one.
    pub invalid: bool,
    /// What the places were found for: (terminal, query, options).
    key: Option<(u64, String, Options)>,
    printed: u64,
    at: Option<Instant>,
    /// What was printed since is not searched yet.
    pub stale: bool,
}

impl Search {
    /// The place of the current one among all, counted from the oldest.
    pub fn number(&self) -> Option<usize> {
        let current = self.current?;
        self.places
            .iter()
            .position(|p| *p == current)
            .map(|i| i + 1)
    }
}

#[derive(Default)]
pub struct Terminals {
    pub tabs: Vec<Tab>,
    pub active: usize,
    started: u64,
    /// The size of the screen of the panel: (rows, columns).
    pub size: Option<(u16, u16)>,
    /// The search bar, when it is open.
    pub search: Option<Search>,
    /// The name being typed for a terminal: (terminal, text).
    pub renaming: Option<(u64, String)>,
    /// The terminal to close once the user says so: something runs in it.
    pub closing: Option<u64>,
    /// Bumped when the screen is to take the keyboard.
    pub grab: u64,
    pub settings: Settings,
    pub french: bool,
    /// The panel is open: its screen is drawn as the shells print.
    pub shown: bool,
    /// The script editor is open beside the screen, and its text, shared by
    /// all the terminals.
    pub scratch_open: bool,
    pub scratch: String,
    /// What the script editor shows: the text, the saved scripts, the runs.
    pub scratch_view: ScratchView,
    pub saved: Vec<Saved>,
    pub history: Vec<Ran>,
    /// A script being named to be kept: (name, text).
    pub saving: Option<(String, String)>,
    /// A script that looks dangerous, and why, waiting for a yes.
    pub confirm: Option<(String, &'static str)>,
    /// A line of the text the cursor is to go to, once.
    pub reveal: Option<usize>,
    /// Where the texts of the script editor are kept.
    pub data_dir: PathBuf,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScratchView {
    #[default]
    Edit,
    Saved,
    History,
}

/// Why a script was not sent.
#[derive(Debug, PartialEq, Eq)]
pub enum NotSent {
    /// There is no terminal to send it to.
    NoTerminal,
    /// A program owns the whole screen (an editor, a pager): the text would
    /// be typed into it.
    FullScreen,
}

/// The name of a folder as a tab says it.
fn folder_name(dir: &Path, home: &Path) -> String {
    if dir == home {
        return "~".to_string();
    }
    dir.file_name().map_or_else(
        || dir.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

impl Terminals {
    pub fn add(&mut self, dir: &Path) -> Result<(), String> {
        let session = Session::spawn_shell(
            self.settings.shell(),
            dir,
            self.size.unwrap_or((24, 80)),
            self.settings.history,
        )?;
        self.push(session);
        Ok(())
    }

    pub fn push(&mut self, session: Arc<Session>) {
        self.started += 1;
        let title = folder_name(&session.cwd(), &home());
        self.tabs.push(Tab {
            id: self.started,
            name: None,
            printed: session.printed(),
            session,
            activity: false,
            running: None,
            ended: None,
            selection: None,
            title,
        });
        self.activate(self.tabs.len() - 1);
    }

    /// The folder a new terminal starts in: the one of the terminal in
    /// front, else `otherwise`.
    pub fn dir_for_new(&self, otherwise: PathBuf) -> PathBuf {
        self.current()
            .filter(|tab| tab.session.is_alive())
            .map(|tab| tab.session.cwd())
            .filter(|dir| dir.is_dir())
            .unwrap_or(otherwise)
    }

    pub fn current(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn current_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    pub fn by_id(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    /// Brings a terminal to the front: it takes the size of the panel and
    /// the keyboard.
    pub fn activate(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        self.active = index;
        let size = self.size;
        let tab = &mut self.tabs[index];
        tab.activity = false;
        if let Some((rows, cols)) = size {
            if tab.session.resize(rows, cols) {
                tab.selection = None;
            }
        }
        self.grab += 1;
    }

    /// The next terminal (or the one before), going round.
    pub fn step(&mut self, forward: bool) {
        let count = self.tabs.len();
        if count > 1 {
            let by = if forward { 1 } else { count - 1 };
            self.activate((self.active + by) % count);
        }
    }

    /// The panel has room for this grid.
    pub fn resize(&mut self, id: u64, rows: u16, cols: u16) {
        self.size = Some((rows, cols));
        if let Some(tab) = self.by_id(id) {
            if tab.session.resize(rows, cols) {
                tab.selection = None;
            }
        }
    }

    /// Closes a terminal, whatever runs in it. The one in front stays in
    /// front when another goes.
    pub fn close(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let gone = self.tabs.remove(index);
        if self.closing == Some(gone.id) {
            self.closing = None;
        }
        if self.renaming.as_ref().is_some_and(|(id, _)| *id == gone.id) {
            self.renaming = None;
        }
        if index < self.active {
            self.active -= 1;
        } else if index == self.active {
            self.activate(self.active.min(self.tabs.len().saturating_sub(1)));
        }
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
    }

    /// Closes a terminal, after asking when a program runs in it.
    pub fn ask_close(&mut self, index: usize) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        if tab.session.running().is_some() {
            self.closing = Some(tab.id);
        } else {
            self.close(index);
        }
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// Looks at every terminal: the ends, the programs that started or
    /// finished, what was printed out of view. Whether the panel is to be
    /// drawn again, and what to tell the user.
    pub fn poll(&mut self, now: Instant) -> (bool, Vec<String>) {
        let mut changed = false;
        let mut notices = Vec::new();
        let mut gone = Vec::new();
        let (shown, active, french, notify) =
            (self.shown, self.active, self.french, self.settings.notify);
        let home = home();
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let seen = shown && index == active;
            if !tab.session.is_alive() && tab.ended.is_none() {
                match tab.session.exit_code() {
                    // A shell left in good order takes its tab with it; the
                    // others stay, so that what they said can be read.
                    Some(0) => gone.push(tab.id),
                    code => tab.ended = Some(code.unwrap_or(1)),
                }
                changed = true;
            }
            let running = tab.session.running();
            let before = tab.running.as_ref().map(|(name, _)| name.clone());
            if running != before {
                if let Some((name, since)) = &tab.running {
                    if running.is_none() && notify && !seen && now.duration_since(*since) >= LONG {
                        notices.push(format!("{} : {name}", t(french, "finished")));
                    }
                }
                tab.running = running.map(|name| (name, now));
                changed = true;
            }
            let printed = tab.session.printed();
            let rang = tab.session.take_bell();
            if !seen && (printed != tab.printed || rang) && !tab.activity {
                tab.activity = true;
                changed = true;
            }
            tab.printed = printed;
            let mut title = match (&tab.name, &tab.running) {
                (Some(name), _) => name.clone(),
                (None, Some((program, _))) => program.clone(),
                (None, None) => folder_name(&tab.session.cwd(), &home),
            };
            if tab.ended.is_some() {
                title = format!("{title} ({})", t(french, "ended"));
            }
            if title != tab.title {
                tab.title = title;
                changed = true;
            }
        }
        for id in gone {
            if let Some(index) = self.index_of(id) {
                self.close(index);
            }
        }
        // Something to confirm that is over needs no answer.
        if let Some(id) = self.closing {
            if self.by_id(id).is_some_and(|tab| tab.running.is_none()) {
                self.closing = None;
                changed = true;
            }
        }
        (changed, notices)
    }

    // ─── Search ──────────────────────────────────────────────────────────

    pub fn open_search(&mut self) {
        if self.search.is_none() {
            self.search = Some(Search::default());
        }
    }

    pub fn close_search(&mut self) {
        self.search = None;
        self.grab += 1;
    }

    /// Closes what is open over the screen, the latest to come first: the
    /// question before a close, the name being typed, the search. The screen
    /// keeps the keyboard. Whether there was something.
    pub fn dismiss(&mut self) -> bool {
        if self.closing.take().is_some() || self.renaming.take().is_some() {
            self.grab += 1;
        } else if self.search.is_some() {
            self.close_search();
        } else {
            return false;
        }
        true
    }

    /// Searches the terminal in front again when what is searched changed,
    /// or when it printed (`now`: without waiting).
    pub fn refresh_search(&mut self, now: bool) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let (id, session) = (tab.id, tab.session.clone());
        let Some(search) = &mut self.search else {
            return;
        };
        let key = (id, search.query.clone(), search.options);
        let printed = session.printed();
        let same = search.key.as_ref() == Some(&key);
        if same && search.printed == printed {
            search.stale = false;
            return;
        }
        if same && !now && search.at.is_some_and(|at| at.elapsed() < RESCAN) {
            search.stale = true;
            return;
        }
        if !same {
            search.current = None;
        }
        search.invalid = false;
        search.places = match buffer::pattern(&search.query, search.options) {
            Ok(Some(pattern)) => {
                let (first, lines) = session.lines();
                buffer::places(first, &lines, &pattern)
            }
            Ok(None) => Vec::new(),
            Err(()) => {
                search.invalid = true;
                Vec::new()
            }
        };
        // The lines keep their numbers: the place stays, unless it left the
        // history; the oldest one left takes over.
        if search.current.is_some_and(|c| !search.places.contains(&c)) {
            search.current = search.places.first().copied();
        }
        search.key = Some(key);
        search.printed = printed;
        search.at = Some(Instant::now());
        search.stale = false;
    }

    /// Goes to the place before the current one (`older`) or after it,
    /// going round; the newest one first.
    pub fn find(&mut self, older: bool) {
        self.refresh_search(true);
        let Some(search) = &mut self.search else {
            return;
        };
        let count = search.places.len();
        if count == 0 {
            search.current = None;
            return;
        }
        let at = search.number().map(|n| n - 1);
        let next = match at {
            Some(at) if older => (at + count - 1) % count,
            Some(at) => (at + 1) % count,
            None if older => count - 1,
            None => 0,
        };
        let place = search.places[next];
        search.current = Some(place);
        if let Some(tab) = self.tabs.get(self.active) {
            tab.session.show_line(place.from.0);
        }
    }

    // ─── Selection ───────────────────────────────────────────────────────

    /// Keeps what was selected, with its text as it is now.
    pub fn select(&mut self, id: u64, from: Cell, to: Cell) {
        let Some(tab) = self.by_id(id) else {
            return;
        };
        let (from, to) = if from <= to { (from, to) } else { (to, from) };
        let (first, lines) = tab.session.lines();
        let text = buffer::text_of(first, &lines, from, to);
        tab.selection = Some(ScreenSelection { from, to, text });
    }

    pub fn select_all(&mut self) {
        let Some(tab) = self.current_mut() else {
            return;
        };
        let (first, lines) = tab.session.lines();
        let cols = tab
            .session
            .with_parser(|p| p.screen().size().1.get())
            .unwrap_or(80);
        // The blank lines under the last one printed are left out.
        let Some(last) = lines
            .iter()
            .rposition(|l| l.cells.iter().any(|(c, _)| *c != ' '))
        else {
            tab.selection = None;
            return;
        };
        let (from, to) = ((first, 0), (first + last as u64, cols.saturating_sub(1)));
        let text = buffer::text_of(first, &lines, from, to);
        tab.selection = Some(ScreenSelection { from, to, text });
    }

    /// Everything the terminal in front printed.
    pub fn all_text(&self) -> Option<String> {
        let tab = self.current()?;
        let (first, lines) = tab.session.lines();
        Some(buffer::all_text(first, &lines)).filter(|t| !t.is_empty())
    }

    /// Puts a text on the command line of the terminal in front, as a paste.
    /// Nothing is run by it where the shell takes pastes as such.
    pub fn send_text(&mut self, text: &str) {
        let _ = self.send(text, false);
    }

    /// Adds a script to the text of the script editor, as a block of its own,
    /// and goes to it.
    pub fn add_to_scratch(&mut self, script: &str, dir: &Path) {
        let (text, line) = crate::scratch::append(&self.scratch, script);
        self.scratch = text;
        crate::scratch::save(dir, &self.scratch);
        self.scratch_view = ScratchView::Edit;
        self.reveal = Some(line);
    }

    /// Keeps a run in the history, with the terminal it went to.
    pub fn record_run(&mut self, text: String, terminal: String) {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let text = text.trim_matches('\n').to_string();
        crate::scratch::record(&mut self.history, Ran { text, terminal, at });
        crate::scratch::save_history(&self.data_dir, &self.history);
    }

    /// Sends a script to the terminal in front and runs it. Where the shell
    /// takes pastes as such it gets the whole text in one go (a block, a
    /// heredoc, a line ending in `\`), then Enter; otherwise it is typed
    /// line by line.
    pub fn run_text(&mut self, text: &str) -> Result<(), NotSent> {
        self.send(text, true)
    }

    fn send(&mut self, text: &str, run: bool) -> Result<(), NotSent> {
        let Some(tab) = self.current_mut() else {
            return Err(NotSent::NoTerminal);
        };
        let (bracketed, full_screen) = tab
            .session
            .with_parser(|p| (p.screen().bracketed_paste(), p.screen().alternate_screen()))
            .unwrap_or((false, false));
        if run && full_screen {
            return Err(NotSent::FullScreen);
        }
        tab.selection = None;
        // No escape sequence may come with it: one could end the paste.
        let safe: String = text
            .replace("\r\n", "\n")
            .chars()
            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
            .collect();
        let safe = safe.trim_end_matches('\n');
        if safe.is_empty() {
            return Ok(());
        }
        if bracketed {
            tab.session
                .write(format!("\x1b[200~{safe}\x1b[201~").as_bytes());
        } else {
            tab.session.write(safe.replace('\n', "\r").as_bytes());
        }
        if run {
            tab.session.write(b"\r");
        }
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::session::tests::{bash, text, wait_for, wait_until};

    fn three() -> Terminals {
        let mut s = Terminals::default();
        for _ in 0..3 {
            s.push(bash(6, 40));
        }
        s
    }

    fn ids(s: &Terminals) -> (Vec<u64>, u64) {
        (
            s.tabs.iter().map(|t| t.id).collect(),
            s.current().map_or(0, |t| t.id),
        )
    }

    #[test]
    fn closing_another_terminal_leaves_the_one_in_front() {
        let mut s = three();
        s.activate(1);
        s.close(0);
        assert_eq!(ids(&s), (vec![2, 3], 2));
        s.close(1);
        assert_eq!(ids(&s), (vec![2], 2));
        let mut s = three();
        s.activate(1);
        s.close(1);
        assert_eq!(ids(&s), (vec![1, 3], 3), "the next one comes");
        s.close(1);
        s.close(0);
        assert_eq!(ids(&s), (vec![], 0));
    }

    #[test]
    fn a_terminal_brought_to_the_front_takes_the_size_and_the_keyboard() {
        let mut s = three();
        let grab = s.grab;
        s.resize(3, 20, 100);
        s.activate(0);
        assert!(s.grab > grab);
        let size = s.tabs[0]
            .session
            .with_parser(|p| p.screen().size())
            .unwrap();
        assert_eq!((size.0.get(), size.1.get()), (20, 100));
        s.step(true);
        assert_eq!(s.active, 1);
        s.step(false);
        s.step(false);
        assert_eq!(s.active, 2, "round");
    }

    #[test]
    fn a_terminal_that_runs_something_is_closed_after_a_yes() {
        let mut s = three();
        s.tabs[2].session.write(b"sleep 20\n");
        let session = s.tabs[2].session.clone();
        assert!(wait_until(|| session.running().is_some()));
        s.ask_close(2);
        assert_eq!((s.tabs.len(), s.closing), (3, Some(3)));
        s.close(2);
        assert_eq!((s.tabs.len(), s.closing), (2, None));
        // An idle one goes at once.
        s.ask_close(1);
        assert_eq!(s.tabs.len(), 1);
    }

    #[test]
    fn a_shell_that_failed_stays_to_be_read_and_one_left_well_goes() {
        let mut s = three();
        s.tabs[0].session.write(b"exit 0\n");
        s.tabs[1].session.write(b"echo broken-$((1+1)); exit 7\n");
        let sessions: Vec<_> = s.tabs.iter().map(|t| t.session.clone()).collect();
        assert!(wait_until(
            || !sessions[0].is_alive() && !sessions[1].is_alive()
        ));
        s.poll(Instant::now());
        assert_eq!(ids(&s).0, [2, 3]);
        assert_eq!(s.tabs[0].ended, Some(7));
        assert!(s.tabs[0].title.ends_with("(ended)"), "{}", s.tabs[0].title);
        assert!(text(&s.tabs[0].session).contains("broken-2"));
    }

    #[test]
    fn tabs_are_named_after_their_folder_or_program_and_tell_what_is_out_of_view() {
        let dir = tempfile::Builder::new().prefix("proj").tempdir().unwrap();
        let name = dir
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let mut s = three();
        s.shown = true;
        let session = s.tabs[0].session.clone();
        session.write(format!("cd '{}'\n", dir.path().display()).as_bytes());
        assert!(wait_until(|| session.cwd().ends_with(&name)));
        s.poll(Instant::now());
        assert_eq!(s.tabs[0].title, name);
        assert!(s.tabs[0].activity, "it printed while another was in front");
        assert!(!s.tabs[2].activity, "the one in front is seen");
        s.activate(0);
        assert!(!s.tabs[0].activity);
        assert_eq!(
            s.dir_for_new("/".into()),
            dir.path().canonicalize().unwrap()
        );
        // A long command ending out of view is told.
        session.write(b"sleep 1\n");
        assert!(wait_until(|| session.running().is_some()));
        s.activate(2);
        let started = Instant::now();
        s.poll(started);
        assert_eq!(s.tabs[0].title, "sleep");
        assert!(wait_until(|| session.running().is_none()));
        let (_, notices) = s.poll(started + LONG);
        assert_eq!(notices, ["Command finished : sleep"]);
        s.tabs[0].name = Some("mine".into());
        s.poll(started + LONG);
        assert_eq!(s.tabs[0].title, "mine");
    }

    #[test]
    fn a_search_counts_every_place_goes_round_and_keeps_its_own_as_text_arrives() {
        let mut s = three();
        let session = s.tabs[2].session.clone();
        // The echo of the command must not hold what is searched.
        session.write(
            b"n=NEED; echo ${n}le-a; seq 1 30; echo ${n}le-b ${n}le-c; seq 31 60; echo end-$((5+5))\n",
        );
        assert!(wait_for(&session, "end-10"));
        s.open_search();
        s.search.as_mut().unwrap().query = "needle".into();
        let counter = |s: &Terminals| {
            let search = s.search.as_ref().unwrap();
            (search.number(), search.places.len())
        };
        let shown = || session.with_parser(|p| p.screen().contents()).unwrap();
        s.find(true);
        assert_eq!(counter(&s), (Some(3), 3), "the newest first");
        assert!(shown().contains("NEEDle-c"));
        s.find(true);
        s.find(true);
        assert_eq!(counter(&s), (Some(1), 3));
        assert!(shown().contains("NEEDle-a"));
        s.find(true);
        assert_eq!(counter(&s), (Some(3), 3), "round");
        s.find(false);
        assert_eq!(counter(&s), (Some(1), 3));
        // What arrives does not move the search from its place.
        let current = s.search.as_ref().unwrap().current;
        session.write(b"echo ${n}le-d; echo more-$((1+1))\n");
        assert!(wait_for(&session, "more-2"));
        s.refresh_search(true);
        assert_eq!(counter(&s), (Some(1), 4));
        assert_eq!(s.search.as_ref().unwrap().current, current);
        let search = s.search.as_mut().unwrap();
        search.query = "(".into();
        search.options.regex = true;
        s.find(true);
        assert!(s.search.as_ref().unwrap().invalid);
        assert_eq!(counter(&s), (None, 0));
    }

    #[test]
    fn a_selection_belongs_to_its_terminal_and_can_take_everything() {
        let mut s = three();
        let session = s.tabs[2].session.clone();
        session.write(b"seq 1 30; echo end-$((5+5))\n");
        assert!(wait_for(&session, "end-10"));
        s.select_all();
        let all = s.current().unwrap().selection.clone().unwrap();
        assert!(all.text.contains("\n1\n2\n3\n") && all.text.contains("end-10"));
        assert!(s.tabs[0].selection.is_none(), "the others have their own");
        // Longer than the screen, and the same text after more arrives.
        assert!(all.to.0 - all.from.0 > 6);
        session.write(b"echo later-$((1+1))\n");
        assert!(wait_for(&session, "later-2"));
        let (first, lines) = session.lines();
        assert!(buffer::text_of(first, &lines, all.from, all.to).starts_with(&all.text));
        let id = s.current().unwrap().id;
        s.select(id, all.from, (all.from.0, 200));
        assert_eq!(
            s.current().unwrap().selection.as_ref().unwrap().text,
            all.text.lines().next().unwrap()
        );
    }

    #[test]
    fn text_sent_from_the_editor_waits_on_the_command_line() {
        let mut s = three();
        let session = s.tabs[2].session.clone();
        // A program that takes pastes as such (as a shell with them on does,
        // the shell of the machine or not), and shows what it is given.
        session.write(b"printf '\\033[?2004h'; cat -v\n");
        assert!(wait_until(|| session
            .with_parser(|p| p.screen().bracketed_paste())
            .unwrap()));
        // The escape that came with the text is gone: it cannot end the paste
        // early (what is left of it is plain text).
        s.send_text("echo sent-$((2+3))\x1b[201~\r\n");
        assert!(
            wait_for(&session, "^[[200~echo sent-$((2+3))[201~^[[201~"),
            "{}",
            text(&session)
        );
        // It is only the text: nothing ran, and nothing was entered.
        std::thread::sleep(Duration::from_millis(300));
        assert!(!text(&session).contains("sent-5"), "{}", text(&session));
    }

    #[test]
    fn a_script_runs_in_the_terminal_in_front_as_one_block() {
        let mut s = Terminals::default();
        assert_eq!(s.run_text("echo x"), Err(NotSent::NoTerminal));
        s.push(bash(6, 40));
        let session = s.tabs[0].session.clone();
        s.run_text("for i in 1 2\ndo echo RUN-$i\ndone").unwrap();
        assert!(wait_for(&session, "RUN-2"));
        // A program that owns the screen gets nothing.
        session.write(b"printf '\\033[?1049h'\r");
        assert!(wait_until(|| session
            .with_parser(|p| p.screen().alternate_screen())
            .unwrap_or(false)));
        assert_eq!(s.run_text("echo no"), Err(NotSent::FullScreen));
    }

    #[test]
    fn text_sent_from_the_editor_is_typed_where_pastes_are_not_taken_as_such() {
        let mut s = three();
        let session = s.tabs[2].session.clone();
        // (`exec`: a shell would turn the mode on again at its next prompt.)
        session.write(b"printf '\\033[?2004l'; exec cat -v\n");
        assert!(wait_for(&session, "2004l"));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!session
            .with_parser(|p| p.screen().bracketed_paste())
            .unwrap());
        s.send_text("one\ntwo");
        // Shown as typed, then given back by `cat` once the line is entered.
        assert!(
            wait_until(|| text(&session).matches("one").count() >= 2),
            "{}",
            text(&session)
        );
        assert!(!text(&session).contains("^[[200~"), "{}", text(&session));
    }

    #[test]
    fn escape_closes_what_is_open_over_the_screen_one_at_a_time() {
        let mut s = three();
        assert!(!s.dismiss(), "nothing open: Escape is the program's");
        s.open_search();
        s.renaming = Some((3, "name".into()));
        s.closing = Some(3);
        let grab = s.grab;
        assert!(s.dismiss() && s.closing.is_none());
        assert!(s.renaming.is_some() && s.search.is_some());
        assert!(s.dismiss() && s.renaming.is_none());
        assert!(s.search.is_some());
        assert!(s.dismiss() && s.search.is_none());
        assert!(s.grab > grab, "the screen keeps the keyboard");
        assert!(!s.dismiss());
        assert_eq!(s.tabs.len(), 3);
    }
}
