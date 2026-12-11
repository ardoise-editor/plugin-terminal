//! The Terminal plugin of Ardoise: shells in pseudo-terminals, in a
//! panel under the editor, one tab each. The editor draws their screens and
//! sends back what is typed; the plugin runs them and keeps their history.

mod buffer;
mod guard;
mod process;
mod scratch;
mod session;
mod settings;
mod snapshot;
mod tabs;
mod text;
mod view;

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ardoise_plugin::protocol::{Context, InitializeParams, Settings, UiEvent};
use ardoise_plugin::ui::ScreenInput;
use ardoise_plugin::{run, Host, Plugin};

use settings::Settings as Own;
use tabs::{home, ScratchView, Terminals};
use text::t;

const PANEL: &str = "terminal";
/// The panel of its settings, in Preferences › Plugins.
const SETTINGS: &str = "settings";
/// The screen is drawn again at most this often while a shell prints.
const FRAME: Duration = Duration::from_millis(33);
/// How often the folders, the programs and the ends are looked at.
const POLL: Duration = Duration::from_millis(500);

struct Terminal {
    shared: Arc<Mutex<Terminals>>,
    /// Where a new shell starts without a terminal in front: the folder of
    /// the file in front, else the first project, else the home folder.
    active_file: Option<PathBuf>,
    workspace: Vec<PathBuf>,
    data_dir: PathBuf,
    /// What the settings panel shows and changes. With an editor that keeps
    /// the changes waiting it replaces what the terminals follow on Apply
    /// only.
    draft: Own,
    /// The editor keeps the changes waiting for Apply.
    waits: bool,
}

impl Terminal {
    fn shared(&self) -> std::sync::MutexGuard<'_, Terminals> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn start_dir(&self) -> PathBuf {
        self.workspace
            .iter()
            .find(|root| {
                self.active_file
                    .as_ref()
                    .is_some_and(|f| f.starts_with(root))
            })
            .or_else(|| self.workspace.first())
            .cloned()
            .unwrap_or_else(home)
    }

    fn new_tab(&self, host: &Host, dir: &Path) {
        let mut s = self.shared();
        if let Err(e) = s.add(dir) {
            host.error(format!("{}: {e}", t(s.french, "failed")));
        }
    }

    /// A new terminal where the one in front is.
    fn new_beside(&self, host: &Host) {
        let dir = self.shared().dir_for_new(self.start_dir());
        self.new_tab(host, &dir);
    }

    /// Sends the block at the cursor, the selection, or everything, to the
    /// terminal in front and runs it. The editor is asked where its cursor
    /// is, off the thread that hears the events.
    fn run_scratch(&self, host: &Host, all: bool) {
        let (shared, host) = (self.shared.clone(), host.clone());
        std::thread::spawn(move || {
            let kept = lock(&shared).scratch.clone();
            let script = match host.editor_state(PANEL, "scratch") {
                Ok(found) if all => found.text,
                Ok(found) => scratch::pick(&found.text, found.cursor, found.anchor),
                Err(_) if all => kept,
                Err(_) => return,
            };
            submit(&shared, &host, script, false);
        });
    }

    /// What the script editor is asked: its views, the scripts kept, the
    /// history, the guard. `None`: not for it; else whether to draw again.
    fn scratch_event(&mut self, host: &Host, event: &UiEvent) -> Option<bool> {
        let action = event.action.as_str();
        let typed = event.text().unwrap_or_default().to_string();
        let index = |verb: &str| -> Option<usize> {
            action.strip_prefix(verb)?.strip_prefix(':')?.parse().ok()
        };
        let dir = self.data_dir.clone();
        let mut s = self.shared();
        match action {
            "scratch_toggle" => {
                s.scratch_open = !s.scratch_open;
                // Closed: the keyboard goes back to the screen.
                if !s.scratch_open {
                    s.grab += 1;
                }
            }
            // The text of the editor: kept, with nothing to draw again unless
            // its blocks changed (the editor holds what is typed in it).
            "scratch" => {
                let changed = scratch::blocks(&s.scratch) != scratch::blocks(&typed);
                s.scratch = typed;
                scratch::save(&dir, &s.scratch);
                return Some(changed);
            }
            "scratch_run" | "scratch_run_all" => {
                drop(s);
                self.run_scratch(host, action == "scratch_run_all");
                return Some(false);
            }
            "scratch_save" => {
                drop(s);
                let (shared, host) = (self.shared.clone(), host.clone());
                std::thread::spawn(move || {
                    let found = host.editor_state(PANEL, "scratch").ok();
                    let mut s = lock(&shared);
                    let text = match found {
                        Some(f) => {
                            scratch::selection(&f.text, f.cursor, f.anchor).unwrap_or(f.text)
                        }
                        None => s.scratch.clone(),
                    };
                    if text.trim().is_empty() {
                        return;
                    }
                    s.saving = Some((scratch::default_name(&text), text));
                    if s.shown {
                        host.render(PANEL, view::panel(&mut s));
                    }
                });
                return Some(false);
            }
            // The name field keeps what is typed in it.
            "save_name" => {
                if let Some((name, _)) = &mut s.saving {
                    *name = typed;
                }
                return Some(false);
            }
            "save_done" => {
                if let Some((name, text)) = s.saving.take() {
                    let name = Some(name.trim().to_string())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| scratch::default_name(&text));
                    s.saved.push(scratch::Saved { name, text });
                    scratch::save_saved(&dir, &s.saved);
                }
            }
            "save_cancel" => s.saving = None,
            "guard_cancel" => s.confirm = None,
            "guard_run" => {
                let Some((script, _)) = s.confirm.take() else {
                    return Some(true);
                };
                drop(s);
                let (shared, host) = (self.shared.clone(), host.clone());
                std::thread::spawn(move || submit(&shared, &host, script, true));
                return Some(false);
            }
            "hist_clear" => {
                s.history.clear();
                scratch::save_history(&dir, &s.history);
            }
            _ => {
                if let Some(view) = action.strip_prefix("scratch_view:") {
                    s.scratch_view = match view {
                        "saved" => ScratchView::Saved,
                        "history" => ScratchView::History,
                        _ => ScratchView::Edit,
                    };
                } else if let Some(i) = index("saved_use") {
                    let text = s.saved.get(i)?.text.clone();
                    s.add_to_scratch(&text, &dir);
                } else if let Some(i) = index("hist_use") {
                    let text = s.history.get(i)?.text.clone();
                    s.add_to_scratch(&text, &dir);
                } else if let Some(i) = index("saved_run").or_else(|| index("hist_run")) {
                    let list = if action.starts_with("saved") {
                        s.saved.get(i).map(|k| k.text.clone())
                    } else {
                        s.history.get(i).map(|r| r.text.clone())
                    };
                    let text = list?;
                    drop(s);
                    let (shared, host) = (self.shared.clone(), host.clone());
                    std::thread::spawn(move || submit(&shared, &host, text, false));
                    return Some(false);
                } else if let Some(i) = index("saved_del") {
                    if i < s.saved.len() {
                        s.saved.remove(i);
                        scratch::save_saved(&dir, &s.saved);
                    }
                } else {
                    let i = index("hist_del")?;
                    if i < s.history.len() {
                        s.history.remove(i);
                        scratch::save_history(&dir, &s.history);
                    }
                }
            }
        }
        Some(true)
    }

    fn draw(&self, host: &Host) {
        let mut s = self.shared();
        for notice in s.poll(Instant::now()).1 {
            host.notify(notice);
        }
        host.render(PANEL, view::panel(&mut s));
    }

    fn draw_settings(&self, host: &Host) {
        let s = self.shared();
        host.render(SETTINGS, view::settings(&self.draft, s.french));
    }

    /// How many settings are changed and not kept.
    fn pending(&self) -> usize {
        let kept = &self.shared().settings;
        let d = &self.draft;
        [
            kept.shell != d.shell,
            kept.font != d.font,
            kept.font_size != d.font_size,
            kept.history != d.history,
            kept.notify != d.notify,
            kept.scratch_guard != d.scratch_guard,
        ]
        .into_iter()
        .filter(|changed| *changed)
        .count()
    }

    /// The terminals follow the draft: it is kept in the data folder.
    fn keep(&self, host: &Host) {
        let mut s = self.shared();
        s.settings = self.draft.clone();
        if let Err(e) = s.settings.save(&self.data_dir) {
            host.error(format!("{}: {e}", t(s.french, "not_saved")));
        }
        if s.shown {
            host.render(PANEL, view::panel(&mut s));
        }
    }

    fn setting(&mut self, host: &Host, event: &UiEvent) {
        let french = self.shared().french;
        if !apply_setting(&mut self.draft, event, french) {
            return;
        }
        if self.waits {
            host.settings_pending(SETTINGS, self.pending());
        } else {
            self.keep(host);
        }
        // Every change is drawn back, what is typed too: the editor knows
        // it for its own.
        self.draw_settings(host);
    }

    /// What was done on a screen: typed, selected, scrolled, resized.
    fn screen_input(&self, id: u64, input: ScreenInput) {
        let mut s = self.shared();
        match input {
            ScreenInput::Resize { rows, cols } => s.resize(id, rows, cols),
            ScreenInput::Select { from, to } => s.select(id, from, to),
            ScreenInput::Input { bytes } => {
                // Escape alone closes what is open over the screen first;
                // the next one is the program's.
                if bytes == [0x1b] && s.dismiss() {
                    return;
                }
                if let Some(tab) = s.by_id(id) {
                    tab.selection = None;
                    tab.session.write(&bytes);
                }
            }
            ScreenInput::Scroll { lines } => {
                if let Some(tab) = s.by_id(id) {
                    tab.session.scroll(lines);
                }
            }
            ScreenInput::Deselect => {
                if let Some(tab) = s.by_id(id) {
                    tab.selection = None;
                }
            }
        }
    }
}

fn lock(shared: &Mutex<Terminals>) -> std::sync::MutexGuard<'_, Terminals> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs a script from the script editor in the terminal in front. What looks
/// dangerous waits for a yes (unless `force`, or the guard is off); what ran
/// goes to the history.
fn submit(shared: &Mutex<Terminals>, host: &Host, script: String, force: bool) {
    let mut s = lock(shared);
    if script.trim().is_empty() {
        return;
    }
    if !force && s.settings.scratch_guard {
        if let Some(why) = guard::danger(&script) {
            s.confirm = Some((script, why));
            if s.shown {
                host.render(PANEL, view::panel(&mut s));
            }
            return;
        }
    }
    s.confirm = None;
    let terminal = s.current().map(|tab| tab.title.clone()).unwrap_or_default();
    match s.run_text(&script) {
        Ok(()) => s.record_run(script, terminal),
        Err(tabs::NotSent::NoTerminal) => host.notify(t(s.french, "scratch_no_terminal")),
        Err(tabs::NotSent::FullScreen) => host.notify(t(s.french, "scratch_full_screen")),
    }
    session::OUTPUT.fetch_add(1, Ordering::Relaxed);
    if s.shown {
        host.render(PANEL, view::panel(&mut s));
    }
}

/// Applies what was done on the settings page; `false` if it was not one
/// of its controls.
fn apply_setting(settings: &mut Own, event: &UiEvent, french: bool) -> bool {
    match event.action.as_str() {
        "shell" => settings.shell = event.text().unwrap_or_default().to_string(),
        "font" => {
            let Some(picked) = event.text() else {
                return false;
            };
            // "Default": the editor's.
            settings.font = if picked == t(french, "size_default") {
                String::new()
            } else {
                picked.to_string()
            };
        }
        "notify" => settings.notify = event.checked().unwrap_or(settings.notify),
        "scratch_guard" => {
            settings.scratch_guard = event.checked().unwrap_or(settings.scratch_guard)
        }
        "font_size" => {
            let Some(picked) = event.text() else {
                return false;
            };
            settings.font_size = if picked == t(french, "size_default") {
                0
            } else {
                picked.parse().unwrap_or(settings.font_size)
            };
        }
        "history" => {
            let Some(picked) = event.text().and_then(|p| p.parse().ok()) else {
                return false;
            };
            settings.history = picked;
        }
        _ => return false,
    }
    true
}

impl Plugin for Terminal {
    fn initialize(&mut self, host: &Host, params: &InitializeParams) {
        self.workspace = params.workspace.clone();
        self.data_dir = params.data_dir.clone();
        let kept = {
            let mut s = self.shared();
            s.french = params.settings.locale.starts_with("fr");
            s.settings = Own::load(&params.data_dir);
            s.scratch = scratch::load(&params.data_dir);
            s.saved = scratch::load_saved(&params.data_dir);
            s.history = scratch::load_history(&params.data_dir);
            s.data_dir = params.data_dir.clone();
            s.settings.clone()
        };
        self.draft = kept;
        // The screen follows what the shells print, a frame at a time.
        let (shared, host) = (self.shared.clone(), host.clone());
        std::thread::spawn(move || {
            let mut seen = session::OUTPUT.load(Ordering::Relaxed);
            let mut polled = Instant::now();
            loop {
                std::thread::sleep(FRAME);
                let now = session::OUTPUT.load(Ordering::Relaxed);
                let printed = now != seen;
                let due = polled.elapsed() >= POLL;
                let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                // A search left behind by what was printed catches up.
                let behind = s.search.as_ref().is_some_and(|search| search.stale);
                if !printed && !due && !behind {
                    continue;
                }
                seen = now;
                let mut changed = printed || behind;
                // The end of a shell is looked at as soon as it prints.
                if due || printed && s.tabs.iter().any(|tab| !tab.session.is_alive()) {
                    polled = Instant::now();
                    let (polled_changed, notices) = s.poll(polled);
                    changed |= polled_changed;
                    for notice in notices {
                        host.notify(notice);
                    }
                }
                if changed && s.shown {
                    host.render(PANEL, view::panel(&mut s));
                }
            }
        });
    }

    fn command(&mut self, host: &Host, command: &str, context: &Context) {
        if !context.workspace.is_empty() {
            self.workspace = context.workspace.clone();
        }
        match command {
            "terminal.toggle" | "terminal.new" => {
                let empty = self.shared().tabs.is_empty();
                if empty || command == "terminal.new" {
                    self.new_beside(host);
                } else {
                    self.shared().grab += 1;
                }
                host.show_panel(PANEL);
                self.draw(host);
            }
            "terminal.here" => {
                let dir = match &context.file {
                    Some(p) if p.is_dir() => p.clone(),
                    Some(p) => p.parent().map(Path::to_path_buf).unwrap_or_else(home),
                    None => self.start_dir(),
                };
                self.new_tab(host, &dir);
                host.show_panel(PANEL);
                self.draw(host);
            }
            _ => {}
        }
    }

    fn panel_opened(&mut self, host: &Host, panel: &str) {
        if panel == SETTINGS {
            self.draw_settings(host);
            return;
        }
        if panel != PANEL {
            return;
        }
        let empty = {
            let mut s = self.shared();
            s.shown = true;
            s.grab += 1;
            if let Some(tab) = s.current_mut() {
                tab.activity = false;
            }
            s.tabs.is_empty()
        };
        if empty {
            let dir = self.start_dir();
            self.new_tab(host, &dir);
        }
        self.draw(host);
    }

    fn panel_closed(&mut self, _: &Host, panel: &str) {
        if panel == PANEL {
            self.shared().shown = false;
        }
    }

    fn ui_event(&mut self, host: &Host, event: &UiEvent) {
        if event.panel == SETTINGS {
            self.setting(host, event);
            return;
        }
        if let Some(id) = event.action.strip_prefix("screen:") {
            let (Ok(id), Some(input)) = (id.parse(), ScreenInput::from_event(event)) else {
                return;
            };
            self.screen_input(id, input);
            // What changes the screen by itself (or what closed over it)
            // shows at the next frame.
            session::OUTPUT.fetch_add(1, Ordering::Relaxed);
            return;
        }
        match self.scratch_event(host, event) {
            Some(true) => {
                self.draw(host);
                return;
            }
            Some(false) => return,
            None => {}
        }
        let typed = event.text().unwrap_or_default().to_string();
        match event.action.as_str() {
            "new" => self.new_beside(host),
            // Text selected in the editor.
            "send_text" => {
                if self.shared().tabs.is_empty() {
                    self.new_beside(host);
                }
                let mut s = self.shared();
                s.send_text(&typed);
                s.grab += 1;
            }
            "search" => {
                let mut s = self.shared();
                if s.search.is_some() {
                    s.close_search();
                } else {
                    s.open_search();
                }
            }
            "find" => self.shared().open_search(),
            "close_search" => self.shared().close_search(),
            "query" => {
                let mut s = self.shared();
                if let Some(search) = &mut s.search {
                    search.query = typed;
                    search.current = None;
                }
                // The newest place is shown as the text is typed.
                s.find(true);
            }
            "older" | "newer" => self.shared().find(event.action == "older"),
            option @ ("opt:case" | "opt:word" | "opt:regex") => {
                let mut s = self.shared();
                if let Some(search) = &mut s.search {
                    let options = &mut search.options;
                    let flag = match option {
                        "opt:case" => &mut options.case,
                        "opt:word" => &mut options.word,
                        _ => &mut options.regex,
                    };
                    *flag = !*flag;
                    search.current = None;
                }
                s.find(true);
            }
            "copy_all" => {
                let text = self.shared().all_text();
                if let Some(text) = text {
                    host.copy(text);
                }
            }
            "select_all" => self.shared().select_all(),
            "clear" => {
                let mut s = self.shared();
                if let Some(tab) = s.current_mut() {
                    tab.selection = None;
                    tab.session.clear();
                }
            }
            "rename" => {
                let mut s = self.shared();
                s.renaming = s.current().map(|tab| (tab.id, tab.title.clone()));
            }
            "name_field" => {
                let mut s = self.shared();
                if let Some((_, name)) = &mut s.renaming {
                    *name = typed;
                }
                // The field keeps what is typed in it: nothing to redraw.
                return;
            }
            "rename_done" => {
                let mut s = self.shared();
                if let Some((id, name)) = s.renaming.take() {
                    if let Some(tab) = s.by_id(id) {
                        // An empty name goes back to the automatic one.
                        tab.name = Some(name.trim().to_string()).filter(|n| !n.is_empty());
                    }
                }
                s.grab += 1;
            }
            "rename_cancel" => {
                let mut s = self.shared();
                s.renaming = None;
                s.grab += 1;
            }
            "prev_tab" | "next_tab" => self.shared().step(event.action == "next_tab"),
            "close_active" => {
                let mut s = self.shared();
                let active = s.active;
                s.ask_close(active);
            }
            "force_close" => {
                let mut s = self.shared();
                if let Some(index) = s.closing.and_then(|id| s.index_of(id)) {
                    s.close(index);
                }
                s.grab += 1;
            }
            "keep" => {
                let mut s = self.shared();
                s.closing = None;
                s.grab += 1;
            }
            action => {
                let Some((verb, index)) = action.split_once(':') else {
                    return;
                };
                let Ok(index) = index.parse::<usize>() else {
                    return;
                };
                let mut s = self.shared();
                match verb {
                    "tab" => s.activate(index),
                    "close" => s.ask_close(index),
                    _ => return,
                }
            }
        }
        self.draw(host);
    }

    fn active_file_changed(&mut self, _: &Host, path: Option<&Path>) {
        if let Some(path) = path {
            self.active_file = Some(path.to_path_buf());
        }
    }

    fn settings_mode(&mut self, host: &Host, draft: bool) {
        self.waits = draft;
        if draft {
            host.settings_pending(SETTINGS, self.pending());
        }
    }

    fn settings_apply(&mut self, host: &Host, panel: &str) {
        if panel != SETTINGS {
            return;
        }
        self.keep(host);
        host.settings_pending(SETTINGS, 0);
    }

    fn settings_cancel(&mut self, host: &Host, panel: &str) {
        if panel != SETTINGS {
            return;
        }
        let kept = self.shared().settings.clone();
        self.draft = kept;
        host.settings_pending(SETTINGS, 0);
        self.draw_settings(host);
    }

    fn settings_reset(&mut self, host: &Host, panel: &str) {
        if panel != SETTINGS {
            return;
        }
        self.draft = Own::default();
        host.settings_pending(SETTINGS, self.pending());
        self.draw_settings(host);
    }

    fn settings_changed(&mut self, host: &Host, settings: &Settings) {
        self.shared().french = settings.locale.starts_with("fr");
        self.draw(host);
    }

    fn shutdown(&mut self, _: &Host) {
        // Dropping the sessions ends the shells and what they started.
        self.shared().tabs.clear();
    }
}

fn main() -> std::io::Result<()> {
    run(Terminal {
        shared: Arc::default(),
        active_file: None,
        workspace: Vec::new(),
        data_dir: PathBuf::new(),
        draft: Own::default(),
        waits: false,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::session::tests::{bash, text, wait_for};

    #[test]
    fn the_font_is_picked_in_a_list_and_default_is_the_editors() {
        let mut settings = Own::default();
        let pick = |settings: &mut Own, value: &str, french| {
            apply_setting(
                settings,
                &UiEvent {
                    panel: SETTINGS.into(),
                    action: "font".into(),
                    value: Some(value.into()),
                },
                french,
            )
        };
        assert!(pick(&mut settings, "Fira Code", true));
        assert_eq!(settings.font(), Some("Fira Code".into()));
        assert!(pick(&mut settings, "Par défaut", true));
        assert_eq!(settings.font(), None);
        let page = serde_json::to_string(&view::settings(&settings, true)).unwrap();
        assert!(page.contains("\"monospace_fonts\":true") && page.contains("Par défaut"));
    }

    fn quiet() -> Host {
        Host::to_writer(std::io::sink())
    }

    fn terminal() -> Terminal {
        Terminal {
            shared: Arc::default(),
            active_file: None,
            workspace: Vec::new(),
            data_dir: PathBuf::new(),
            draft: Own::default(),
            waits: false,
        }
    }

    fn pick(action: &str, value: serde_json::Value) -> UiEvent {
        UiEvent {
            panel: SETTINGS.into(),
            action: action.into(),
            value: Some(value),
        }
    }

    #[test]
    fn with_an_editor_that_waits_the_terminals_follow_what_was_applied_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = terminal();
        t.data_dir = dir.path().to_path_buf();
        let host = quiet();
        t.settings_mode(&host, true);
        t.setting(&host, &pick("shell", serde_json::json!("/bin/zsh")));
        t.setting(&host, &pick("notify", serde_json::json!(false)));
        assert_eq!(t.pending(), 2);
        assert_eq!(t.shared().settings, Own::default(), "not applied yet");
        assert!(!dir.path().join("settings.json").exists());
        // Cancel goes back; Reset waits like a change; Apply keeps it.
        t.settings_cancel(&host, SETTINGS);
        assert_eq!((t.pending(), t.draft.clone()), (0, Own::default()));
        t.setting(&host, &pick("shell", serde_json::json!("/bin/zsh")));
        t.settings_reset(&host, SETTINGS);
        assert_eq!(t.draft, Own::default());
        t.setting(&host, &pick("font_size", serde_json::json!("16")));
        t.settings_apply(&host, SETTINGS);
        assert_eq!(t.shared().settings.font_size, 16);
        assert_eq!(Own::load(dir.path()).font_size, 16);
        assert_eq!(t.pending(), 0);
    }

    #[test]
    fn with_an_editor_that_does_not_wait_a_change_is_kept_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = terminal();
        t.data_dir = dir.path().to_path_buf();
        t.setting(&quiet(), &pick("notify", serde_json::json!(false)));
        assert!(!t.shared().settings.notify);
        assert!(!Own::load(dir.path()).notify);
    }

    /// What the screen sends for Escape: it closes the search and doesn't
    /// reach the shell; with nothing open, it does.
    #[test]
    fn escape_in_the_terminal_closes_the_search_before_reaching_the_shell() {
        let terminal = Terminal {
            shared: Arc::default(),
            active_file: None,
            workspace: Vec::new(),
            data_dir: PathBuf::new(),
            draft: Own::default(),
            waits: false,
        };
        let session = bash(6, 60);
        terminal.shared().push(session.clone());
        terminal.shared().open_search();
        session.write(b"cat -v\n");
        assert!(wait_for(&session, "cat -v"));
        let escape = || ScreenInput::Input { bytes: vec![0x1b] };
        let enter = || ScreenInput::Input { bytes: vec![b'\r'] };
        terminal.screen_input(1, escape());
        assert!(terminal.shared().search.is_none());
        terminal.screen_input(1, enter());
        std::thread::sleep(Duration::from_millis(200));
        assert!(!text(&session).contains("^["), "{}", text(&session));
        terminal.screen_input(1, escape());
        terminal.screen_input(1, enter());
        assert!(wait_for(&session, "^["), "{}", text(&session));
        session.write(b"\x03");
    }
}
