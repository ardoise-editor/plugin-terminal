//! What the panel and the settings page show.

use ardoise_plugin::ui::*;

use crate::buffer;
use crate::settings::{Settings, HISTORIES, SIZES};
use crate::snapshot;
use crate::tabs::{Tab, Terminals};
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

/// The script editor: Run, Run all, the guard, where it runs, and the text.
fn scratch(s: &Terminals) -> Node {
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
        // Run all everything.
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
        fill(),
        button(t(f, "close"), "scratch_toggle")
            .button_style(ButtonStyle::Ghost)
            .icon("x"),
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
    body.push(text(target).style(TextStyle::Muted));
    // Each block of lines is framed when the cursor is in it: the one Run
    // runs.
    body.push(editor("scratch", &s.scratch, "sh").regions(crate::scratch::blocks(&s.scratch)));
    column(body).spacing(4.0)
}

/// The "forward" glyph of the Nerd Fonts: two arrows to the right.
const FORWARD: &str = "\u{f04e}";

pub fn panel(s: &mut Terminals) -> Node {
    s.refresh_search(false);
    let s = &*s;
    let mut body = vec![tab_bar(s)];
    body.extend(search_bar(s));
    body.extend(prompts(s));
    match s.current() {
        Some(tab) => {
            if let Some(screen) = screen(s, tab) {
                let screen = Node::Screen(Box::new(screen));
                body.push(if s.scratch_open {
                    side_by_side(screen, scratch(s))
                } else {
                    screen
                });
            }
        }
        None if s.scratch_open => body.push(side_by_side(
            text(t(s.french, "none")).style(TextStyle::Muted),
            scratch(s),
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
    fn the_script_editor_has_run_run_all_and_the_guard() {
        let mut s = Terminals::default();
        s.push(bash(6, 40));
        s.scratch_open = true;
        let page = |s: &mut Terminals| serde_json::to_string(&panel(s)).unwrap();
        let text = page(&mut s);
        for part in ["scratch_run", "scratch_run_all", "scratch_toggle"] {
            assert!(text.contains(part), "{part}");
        }
        // Nothing of the kept scripts or the history is left.
        assert!(!text.contains("scratch_view") && !text.contains("scratch_save"));
        // A script that looks dangerous waits for a yes.
        s.confirm = Some(("rm -rf x".into(), "guard_rm"));
        let text = page(&mut s);
        for part in ["guard_run", "guard_cancel", "deletes files"] {
            assert!(text.contains(part), "{part}\n{text}");
        }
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
