# Terminal — an Ardoise Editor plugin

Shells in tabs under the editor of [Ardoise Editor](https://github.com/ardoise-editor/ardoise): your `$SHELL` in a pseudo-terminal (xterm-256color, true color, the mouse for vim or htop).

- **Tabs** are named after their folder or the program that runs, and can be renamed. A new terminal starts in the folder of the one in front. A dot marks a tab where something was printed out of view, and the end of a long command there is told.
- Closing a terminal where a program runs asks first. A shell that ends with an error stays, to be read.
- **Selection:** drag (past the edge to go on into the history), double click for a word, triple click for a line, Select all. On Linux a selection is pasted with the middle button. Wrapped lines are copied as one.
- **Search** in the whole history, with case, whole word and regular expression: Enter goes up, Shift+Enter down, Escape closes (from the field or from the terminal: a second Escape then reaches the program).
- **Links:** web addresses and `file:line` are underlined under the pointer and opened with Ctrl+click (Cmd on macOS).
- **Right click:** Copy, Paste, Select all, Copy all output, Find, Clear, New, Rename, Previous, Next, Close.
- **Shortcuts**, with Ctrl+Shift (Cmd on macOS): C and V copy and paste, A selects all, F finds, K clears, T opens a terminal, W closes it. Ctrl+PageUp / PageDown change of terminal, Shift+PageUp / PageDown go through the history, Ctrl+Insert and Shift+Insert copy and paste.
- **From the editor:** *Send to Terminal* puts the selected text on the command line.
- **Script editor** (needs Ardoise 2.20): the file button of the tab bar opens a small editor beside the screen, one text shared by all the terminals and kept between sessions. Paste commands or a script there; the blocks of lines (between blank lines) are framed as you move, and Run (Cmd/Ctrl+Enter) sends the selection, or the framed block, to the terminal in front, which is named above the editor; Run all (Cmd/Ctrl+Shift+Enter) sends everything. A shell that takes pastes as such gets the text as one block (loops, heredocs, `\` continuations); a program that fills the screen (vim, less) gets nothing. **Kept** holds scripts you name (the disk button keeps the selection, or the whole text); **History** lists what was run, newest first. Click a row to add it to the editor, or run it at once. Before something that looks dangerous runs (`rm -r`, `sudo`, `dd of=`, `curl | sh`, `git push --force`, a long script…) it asks; this can be turned off in the settings.
- **Settings** (Preferences › Plugins): shell, font, size of the text, lines of history, notification, and a button to go back to the defaults.

## Build

```sh
cargo test
cargo build --release && mkdir -p bin && cp target/release/terminal bin/
```

## License

MIT
