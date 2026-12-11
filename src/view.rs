//! What the panel and the settings page show.

use ardoise_plugin::ui::*;

use crate::buffer;
use crate::settings::{Settings, HISTORIES, SIZES};
use crate::snapshot;
use crate::tabs::{ScratchView, Tab, Terminals};
use crate::text::t;

/// What the right click on the screen offers besides Copy and Paste, with
/// the shortcuts.
fn screen_menu(french: bool) -> Vec<ScreenAction> {
    let entry = |label: &str, action: &str, key: Option<&str>, separated| ScreenAction {
        label: t(french, label).to_string(),
        action: action.to_string(),
        key: key.map(str::to_string),
        separated,
    };
    vec![
        entry("select_all", "select_all", Some("a"), false),
        entry("copy_all", "copy_all", None, false),
        entry("find", "find", Some("f"), true),
        entry("clear", "clear", Some("k"), false),
        entry("new", "new", Some("t"), true),
        entry("rename", "rename", None, false),
        entry("prev_tab", "prev_tab", Some("PageUp"), false),
        entry("next_tab", "next_tab", Some("PageDown"), false),
        entry("close_terminal", "close_active", Some("w"), false),
    ]
}

fn toggle(label: &str, action: &str, on: bool) -> Node {
    button(label, action).button_style(if on {
        ButtonStyle::Outline
    } else {
        ButtonStyle::Ghost
    })
}

fn tab_bar(s: &Terminals) -> Node {
    let f = s.french;
    // Each terminal is a tab with its own cross; the new one is a picto,
    // and the search is a picto at the right of the panel.
    let mut bar: Vec<Node> = Vec::new();
    for (i, tab) in s.tabs.iter().enumerate() {
        let mark = if tab.activity { "● " } else { "" };
        bar.push(toggle(
            &format!("{mark}{}", tab.title),
            &format!("tab:{i}"),
            i == s.active,
        ));
        bar.push(
            button(t(f, "close"), format!("close:{i}"))
                .button_style(ButtonStyle::Ghost)
                .icon("x"),
        );
    }
    bar.push(
        button(t(f, "new"), "new")
            .button_style(ButtonStyle::Ghost)
            .icon("plus"),
    );
    bar.push(fill());
    bar.push(
        toggle(t(f, "scratch"), "scratch_toggle", s.scratch_open)
            .icon("file-code")
            .tooltip(t(f, "scratch")),
    );
    bar.push(
        toggle(t(f, "find"), "search", s.search.is_some())
            .icon("search")
            .enabled(!s.tabs.is_empty()),
    );
    row(bar).spacing(4.0)
}

fn search_bar(s: &Terminals) -> Option<Node> {
    let search = s.search.as_ref()?;
    let f = s.french;
    let count = if search.query.is_empty() {
        String::new()
    } else if search.invalid {
        t(f, "invalid").to_string()
    } else {
        match search.number() {
            Some(number) => format!("{number}/{}", search.places.len()),
            None if search.places.is_empty() => t(f, "not_found").to_string(),
            None => format!("{}", search.places.len()),
        }
    };
    // As in the editor: Enter goes on (up, towards older lines),
    // Shift+Enter goes back, Escape closes.
    Some(
        row([
            input("query", &search.query, t(f, "find_hint"))
                .focused()
                .on_submit("older")
                .on_submit_back("newer")
                .on_cancel("close_search"),
            toggle("Aa", "opt:case", search.options.case),
            toggle(t(f, "word_short"), "opt:word", search.options.word),
            toggle(".*", "opt:regex", search.options.regex),
            text(count).style(TextStyle::Muted),
            button("↑", "older").button_style(ButtonStyle::Ghost),
            button("↓", "newer").button_style(ButtonStyle::Ghost),
            button(t(f, "close"), "close_search")
                .button_style(ButtonStyle::Ghost)
                .icon("x"),
        ])
        .spacing(4.0),
    )
}

/// The questions and the fields over the screen.
fn prompts(s: &Terminals) -> Vec<Node> {
    let f = s.french;
    let mut out = Vec::new();
    if let Some(tab) = s.closing.and_then(|id| s.tabs.iter().find(|t| t.id == id)) {
        let name = tab.session.running().unwrap_or_else(|| tab.title.clone());
        out.push(
            row([
                text(format!("« {name} » {}", t(f, "still_running"))),
                button(t(f, "close_anyway"), "force_close").button_style(ButtonStyle::Danger),
                button(t(f, "keep"), "keep"),
            ])
            .spacing(8.0),
        );
    }
    if let Some((_, name)) = &s.renaming {
        out.push(
            row([
                input("name_field", name, t(f, "name_hint"))
                    .focused()
                    .on_submit("rename_done")
                    .on_cancel("rename_cancel"),
                button(t(f, "rename"), "rename_done"),
            ])
            .spacing(4.0),
        );
    }
    if let Some((index, code)) = s.current().and_then(|tab| tab.ended).map(|c| (s.active, c)) {
        out.push(
            row([
                text(format!("{} (code {code})", t(f, "shell_ended"))).style(TextStyle::Error),
                button(t(f, "close_terminal"), format!("close:{index}")),
            ])
            .spacing(8.0),
        );
    }
    out
}

fn screen(s: &Terminals, tab: &Tab) -> Option<Screen> {
    let dir = tab.session.cwd();
    let id = format!("screen:{}", tab.id);
    let mut screen = tab.session.with_parser(|parser| {
        let top = buffer::top(parser);
        snapshot::screen(&id, parser.screen(), &dir, top)
    })?;
    if let (Some(search), Some(top)) = (&s.search, screen.top) {
        screen.marks = buffer::marks(
            &search.places,
            search.current,
            top,
            screen.size.0,
            screen.size.1,
        );
    }
    screen.selection = tab.selection.clone();
    screen.menu = screen_menu(s.french);
    screen.focus = s.grab;
    screen.font = s.settings.font();
    screen.font_size = s.settings.font_size();
    Some(screen)
}

/// The screen and the editor, with a line between them to drag.
fn side_by_side(screen: Node, editor: Node) -> Node {
    let mut node = split(screen, editor, 0.62);
    if let Node::Split { id, .. } = &mut node {
        *id = Some("scratch_split".into());
    }
    node
}

fn view_tab(s: &Terminals, key: &str, view: ScratchView) -> Node {
    toggle(
        t(s.french, key),
        &format!("scratch_view:{}", view_name(view)),
        s.scratch_view == view,
    )
}

pub fn view_name(view: ScratchView) -> &'static str {
    match view {
        ScratchView::Edit => "edit",
        ScratchView::Saved => "saved",
        ScratchView::History => "history",
    }
}

/// A picto button with its tooltip.
fn picto(f: bool, key: &str, action: String, icon: &str) -> Node {
    button(t(f, key), action)
        .button_style(ButtonStyle::Ghost)
        .icon(icon)
        .tooltip(t(f, key))
}

/// The script editor: its three views (the text, the scripts kept, what was
/// run) and, in the first, where it runs, Run, Run all, Keep, and the text.
fn scratch(s: &Terminals, reveal: Option<usize>) -> Node {
    let f = s.french;
    let tabs = row([
        view_tab(s, "scratch_edit", ScratchView::Edit),
        view_tab(s, "scratch_saved", ScratchView::Saved),
        view_tab(s, "scratch_history", ScratchView::History),
        fill(),
        button(t(f, "close"), "scratch_toggle")
            .button_style(ButtonStyle::Ghost)
            .icon("x"),
    ])
    .spacing(4.0);
    let body = match s.scratch_view {
        ScratchView::Edit => scratch_edit(s, reveal),
        ScratchView::Saved => scratch_saved(s),
        ScratchView::History => scratch_history(s),
    };
    column([tabs, body]).spacing(4.0)
}

fn scratch_edit(s: &Terminals, reveal: Option<usize>) -> Node {
    let f = s.french;
    let target = match s.current() {
        Some(tab) => format!(
            "{} : {} · {}",
            t(f, "scratch_target"),
            tab.title,
            tab.session.cwd().display()
        ),
        None => t(f, "scratch_no_terminal").to_string(),
    };
    let ready = s.current().is_some();
    let modifier = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    let mut body = vec![row([
        // Pictos with a tooltip: Run runs the selection or the block framed,
        // Run all everything; the third keeps the script.
        button(t(f, "scratch_run"), "scratch_run")
            .icon("play")
            .tooltip(format!("{} ({}+Enter)", t(f, "scratch_run"), modifier))
            .key("Ctrl+Enter")
            .enabled(ready),
        button(t(f, "scratch_run_all"), "scratch_run_all")
            .icon(FORWARD)
            .tooltip(format!(
                "{} ({}+Shift+Enter)",
                t(f, "scratch_run_all"),
                modifier
            ))
            .key("Ctrl+Shift+Enter")
            .enabled(ready),
        picto(f, "scratch_save", "scratch_save".into(), "save"),
    ])
    .spacing(4.0)];
    // The guard: what looks dangerous waits for a yes.
    if let Some((_, why)) = &s.confirm {
        body.push(text(format!("⚠ {}", t(f, why))).style(TextStyle::Error));
        body.push(
            row([
                button(t(f, "scratch_run_anyway"), "guard_run").button_style(ButtonStyle::Danger),
                button(t(f, "scratch_cancel"), "guard_cancel"),
            ])
            .spacing(4.0),
        );
    }
    // A script being named to be kept.
    if let Some((name, _)) = &s.saving {
        body.push(
            row([
                input("save_name", name, t(f, "scratch_name_hint"))
                    .focused()
                    .on_submit("save_done")
                    .on_cancel("save_cancel"),
                button(t(f, "scratch_keep"), "save_done"),
            ])
            .spacing(4.0),
        );
    }
    body.push(text(target).style(TextStyle::Muted));
    // Each block of lines is framed when the cursor is in it: the one Run
    // runs.
    let mut text_editor =
        editor("scratch", &s.scratch, "sh").regions(crate::scratch::blocks(&s.scratch));
    if let Some(line) = reveal {
        let at = EditorPos { line, column: 0 };
        text_editor = text_editor.selection(EditorSelection {
            anchor: at,
            cursor: at,
        });
    }
    body.push(text_editor);
    column(body).spacing(4.0)
}

/// The first line of a script, short, for a row.
fn first_line(script: &str) -> String {
    let first = script.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let mut line: String = first.trim().chars().take(60).collect();
    if first.trim().chars().count() > 60
        || script.lines().filter(|l| !l.trim().is_empty()).count() > 1
    {
        line.push('…');
    }
    line
}

fn scratch_saved(s: &Terminals) -> Node {
    let f = s.french;
    if s.saved.is_empty() {
        return text(t(f, "scratch_no_saved")).style(TextStyle::Muted);
    }
    let ready = s.current().is_some();
    let rows: Vec<Node> = s
        .saved
        .iter()
        .enumerate()
        .map(|(i, saved)| {
            row([
                button(&saved.name, format!("saved_use:{i}"))
                    .button_style(ButtonStyle::Ghost)
                    .tooltip(format!(
                        "{}: {}",
                        t(f, "scratch_add"),
                        first_line(&saved.text)
                    )),
                fill(),
                picto(f, "scratch_run_this", format!("saved_run:{i}"), "play").enabled(ready),
                picto(f, "scratch_delete", format!("saved_del:{i}"), "trash-2"),
            ])
            .spacing(4.0)
        })
        .collect();
    scroll(column(rows).spacing(2.0))
}

fn scratch_history(s: &Terminals) -> Node {
    let f = s.french;
    if s.history.is_empty() {
        return text(t(f, "scratch_no_history")).style(TextStyle::Muted);
    }
    let ready = s.current().is_some();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut rows = vec![row([
        fill(),
        picto(f, "scratch_clear", "hist_clear".into(), "trash-2"),
    ])];
    for (i, ran) in s.history.iter().enumerate() {
        rows.push(
            row([
                button(first_line(&ran.text), format!("hist_use:{i}"))
                    .button_style(ButtonStyle::Ghost)
                    .tooltip(t(f, "scratch_add")),
                fill(),
                text(format!(
                    "{} · {}",
                    ran.terminal,
                    crate::scratch::ago(now, ran.at, f)
                ))
                .style(TextStyle::Muted),
                picto(f, "scratch_run_this", format!("hist_run:{i}"), "play").enabled(ready),
                picto(f, "scratch_delete", format!("hist_del:{i}"), "x"),
            ])
            .spacing(4.0),
        );
    }
    scroll(column(rows).spacing(2.0))
}

/// The "forward" glyph of the Nerd Fonts: two arrows to the right.
const FORWARD: &str = "\u{f04e}";

pub fn panel(s: &mut Terminals) -> Node {
    s.refresh_search(false);
    // The cursor goes to a line once, then the editor is left alone.
    let reveal = s.reveal.take();
    let s = &*s;
    let mut body = vec![tab_bar(s)];
    body.extend(search_bar(s));
    body.extend(prompts(s));
    match s.current() {
        Some(tab) => {
            if let Some(screen) = screen(s, tab) {
                let screen = Node::Screen(Box::new(screen));
                body.push(if s.scratch_open {
                    side_by_side(screen, scratch(s, reveal))
                } else {
                    screen
                });
            }
        }
        None if s.scratch_open => body.push(side_by_side(
            text(t(s.french, "none")).style(TextStyle::Muted),
            scratch(s, reveal),
        )),
        None => body.push(text(t(s.french, "none")).style(TextStyle::Muted)),
    }
    column(body).spacing(4.0)
}

pub fn settings(s: &Settings, french: bool) -> Node {
    let f = french;
    // A title with its “?”: the bubble says what the hint under it used to.
    let label = |key: &str, hint: Option<&str>| {
        let title = text(t(f, key)).style(TextStyle::Bold);
        match hint {
            Some(hint) => row([title, help(t(f, key), t(f, hint))]).spacing(8.0),
            None => row([title]),
        }
    };
    let default_size = t(f, "size_default").to_string();
    let sizes = std::iter::once(default_size.clone()).chain(SIZES.iter().map(u16::to_string));
    let size = s.font_size().map_or(default_size, |size| size.to_string());
    card([
        label("set_shell", Some("set_shell_hint")),
        input("shell", &s.shell, "$SHELL"),
        label("set_font", Some("set_font_hint")),
        select(
            "font",
            [t(f, "size_default").to_string()],
            Some(s.font().unwrap_or_else(|| t(f, "size_default").to_string())),
        )
        .with_monospace_fonts(),
        label("set_size", None),
        select("font_size", sizes, Some(size)),
        label("set_history", Some("set_history_hint")),
        select(
            "history",
            HISTORIES.iter().map(usize::to_string),
            Some(s.history.to_string()),
        ),
        checkbox("notify", t(f, "set_notify"), s.notify),
        checkbox("scratch_guard", t(f, "set_scratch_guard"), s.scratch_guard),
    ])
    .spacing(10.0)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::session::tests::{bash, wait_for};

    #[test]
    fn the_panel_shows_the_tabs_the_screen_its_menu_and_the_search() {
        let mut s = Terminals::default();
        s.push(bash(6, 40));
        s.push(bash(6, 40));
        let page = |s: &mut Terminals| serde_json::to_string(&panel(s)).unwrap();
        let text = page(&mut s);
        for part in [
            "\"type\":\"screen\"",
            "\"id\":\"screen:2\"",
            "tab:1",
            "close:0",
            "close:1",
            "\"icon\":\"search\"",
            "select_all",
            "\"key\":\"PageUp\"",
            "\"focus\":",
            "\"top\":",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        // A cross on each tab, no Close button.
        assert!(!text.contains("\"action\":\"close\""));
        s.open_search();
        let session = s.tabs[1].session.clone();
        session.write(b"echo WORD-$((1+1))\n");
        assert!(wait_for(&session, "\nWORD-2"));
        s.search.as_mut().unwrap().query = "word-2".into();
        s.find(true);
        let text = page(&mut s);
        for part in [
            "\"focus\":true",
            "\"submit_back\":\"newer\"",
            "\"cancel\":\"close_search\"",
            "opt:regex",
            "\"current\":true",
            "1/1",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        // The script editor is a split beside the screen, with its two runs.
        s.scratch_open = true;
        s.scratch = "ls".into();
        let text = page(&mut s);
        for part in [
            "\"type\":\"split\"",
            "scratch_split",
            "\"id\":\"scratch\"",
            "scratch_run_all",
            "\"regions\":[[0,0]]",
            "Ctrl+Enter",
            "Runs in",
            "\u{f04e}",
            "\"tooltip\":",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        s.scratch_open = false;
        assert!(!page(&mut s).contains("scratch_split"));
        s.close_search();
        s.closing = Some(2);
        s.renaming = Some((2, "name".into()));
        s.tabs[1].ended = Some(7);
        let text = page(&mut s);
        for part in ["force_close", "keep", "name_field", "(code 7)"] {
            assert!(text.contains(part), "{part}");
        }
        s.close(1);
        s.close(0);
        assert!(page(&mut s).contains("No terminal"));
    }

    #[test]
    fn the_script_editor_has_its_views_the_guard_and_the_name_field() {
        use crate::scratch::{Ran, Saved};
        let mut s = Terminals::default();
        s.push(bash(6, 40));
        s.scratch_open = true;
        let page = |s: &mut Terminals| serde_json::to_string(&panel(s)).unwrap();
        // The three views are tabs; the text has Keep.
        let text = page(&mut s);
        for part in ["scratch_view:saved", "scratch_view:history", "scratch_save"] {
            assert!(text.contains(part), "{part}");
        }
        // A script that looks dangerous waits for a yes; a name is asked.
        s.confirm = Some(("rm -rf x".into(), "guard_rm"));
        s.saving = Some(("deploy".into(), "make".into()));
        let text = page(&mut s);
        for part in [
            "guard_run",
            "guard_cancel",
            "deletes files",
            "save_name",
            "save_done",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        // What was kept and what was run, each with its three actions.
        s.scratch_view = ScratchView::Saved;
        assert!(page(&mut s).contains("No script kept"));
        s.saved.push(Saved {
            name: "deploy".into(),
            text: "make\nmake install".into(),
        });
        let text = page(&mut s);
        for part in ["saved_use:0", "saved_run:0", "saved_del:0", "deploy"] {
            assert!(text.contains(part), "{part}");
        }
        s.scratch_view = ScratchView::History;
        assert!(page(&mut s).contains("Nothing run yet"));
        s.history.push(Ran {
            text: "ls -la".into(),
            terminal: "tmp".into(),
            at: 0,
        });
        let text = page(&mut s);
        for part in [
            "hist_use:0",
            "hist_run:0",
            "hist_del:0",
            "hist_clear",
            "ls -la",
        ] {
            assert!(text.contains(part), "{part}");
        }
        // The cursor goes to a line once.
        s.scratch_view = ScratchView::Edit;
        s.reveal = Some(3);
        assert!(page(&mut s).contains("\"selection\""));
        assert!(!page(&mut s).contains("\"selection\""));
    }

    #[test]
    fn the_settings_page_has_every_setting() {
        let page = serde_json::to_string(&settings(&Settings::default(), false)).unwrap();
        for id in [
            "shell",
            "font",
            "font_size",
            "history",
            "notify",
            "scratch_guard",
        ] {
            assert!(page.contains(&format!("\"id\":\"{id}\"")), "{id}");
        }
    }
}
