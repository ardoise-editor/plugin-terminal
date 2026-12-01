//! A shell in a pseudo-terminal, its output parsed by `vt100` into a grid
//! of cells.

use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, Weak};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

use crate::buffer::{self, Events, Line, Parser};
use crate::process;

pub const SCROLLBACK: usize = 5_000;

/// Counts what the shells print (and their ends): the repaint waits for it.
pub static OUTPUT: AtomicU64 = AtomicU64::new(0);

/// The replies to the queries found in what a program wrote: the position of
/// the cursor (`CSI 6 n`), the status (`CSI 5 n`) and the kind of terminal
/// (`CSI c`, `CSI > c`).
fn queries_answered(chunk: &[u8], screen: &vt100::Screen) -> Vec<u8> {
    let mut reply = Vec::new();
    let has = |needle: &[u8]| chunk.windows(needle.len()).any(|w| w == needle);
    if has(b"\x1b[6n") {
        let (row, col) = screen.cursor_position();
        reply.extend(format!("\x1b[{};{}R", row + 1, col + 1).bytes());
    }
    if has(b"\x1b[5n") {
        reply.extend(b"\x1b[0n");
    }
    if has(b"\x1b[c") || has(b"\x1b[0c") {
        reply.extend(b"\x1b[?1;2c");
    }
    if has(b"\x1b[>c") || has(b"\x1b[>0c") {
        reply.extend(b"\x1b[>0;0;0c");
    }
    reply
}

fn nonzero(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n.max(1)).unwrap_or(NonZeroU16::MIN)
}

fn new_parser(rows: u16, cols: u16, history: usize) -> Parser {
    Parser::new_with_callbacks(nonzero(rows), nonzero(cols), history, Events::default())
}

// ─── The shell ──────────────────────────────────────────────────────────────

/// A shell running in a pseudo-terminal.
pub struct Session {
    parser: Mutex<Parser>,
    /// What is typed goes to a thread of its own: a program that does not
    /// read (a large paste) must not hold the plugin.
    input: mpsc::Sender<Vec<u8>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    child: Mutex<Box<dyn Child + Send + Sync>>,
    alive: AtomicBool,
    size: Mutex<(u16, u16)>,
    /// Where the shell was started.
    cwd: PathBuf,
    shell_pid: Option<u32>,
    /// Counts what this shell printed.
    printed: AtomicU64,
}

impl Session {
    /// `shell` (none: the user's), started in `cwd`.
    pub fn spawn_shell(
        shell: Option<&str>,
        cwd: &Path,
        (rows, cols): (u16, u16),
        history: usize,
    ) -> Result<Arc<Session>, String> {
        let shell = shell
            .map(str::to_string)
            .or_else(|| std::env::var("SHELL").ok())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/sh".to_string());
        let mut command = CommandBuilder::new(shell);
        // macOS terminals start login shells, which is what sets the PATH.
        if cfg!(target_os = "macos") {
            command.arg("-l");
        }
        command.cwd(cwd);
        Self::spawn_command(command, cwd, (rows, cols), history)
    }

    pub fn spawn_command(
        mut command: CommandBuilder,
        cwd: &Path,
        (rows, cols): (u16, u16),
        history: usize,
    ) -> Result<Arc<Session>, String> {
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| e.to_string())?;
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|e| e.to_string())?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let mut writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let (input, typed) = mpsc::channel::<Vec<u8>>();
        // It ends with the session (no one sends any more) or with the
        // shell (the write fails).
        std::thread::spawn(move || {
            for bytes in typed {
                if writer
                    .write_all(&bytes)
                    .and_then(|()| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });

        let shell_pid = child.process_id();
        let session = Arc::new(Session {
            parser: Mutex::new(new_parser(rows, cols, history)),
            input,
            master: Mutex::new(pair.master),
            child: Mutex::new(child),
            alive: AtomicBool::new(true),
            size: Mutex::new((rows, cols)),
            cwd: cwd.to_path_buf(),
            shell_pid,
            printed: AtomicU64::new(0),
        });

        // The thread holds only a weak reference: dropping the session kills
        // the shell, which ends the read.
        let weak: Weak<Session> = Arc::downgrade(&session);
        std::thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let Some(session) = weak.upgrade() else { break };
                        let reply = match session.parser.lock() {
                            Ok(mut parser) => {
                                parser.process(&buffer[..n]);
                                queries_answered(&buffer[..n], parser.screen())
                            }
                            Err(_) => Vec::new(),
                        };
                        // What a program asks of the terminal (where the
                        // cursor is, what the terminal is) is answered, or
                        // it waits for a reply that never comes.
                        if !reply.is_empty() {
                            session.send(reply);
                        }
                        session.printed.fetch_add(1, Ordering::Relaxed);
                        OUTPUT.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            if let Some(session) = weak.upgrade() {
                session.alive.store(false, Ordering::Relaxed);
            }
            OUTPUT.fetch_add(1, Ordering::Relaxed);
        });
        Ok(session)
    }

    fn send(&self, bytes: Vec<u8>) {
        let _ = self.input.send(bytes);
    }

    /// Sends bytes to the shell, as typed.
    pub fn write(&self, bytes: &[u8]) {
        self.send(bytes.to_vec());
        // Typing brings the view back to the live screen.
        self.scroll_to_bottom();
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    /// How the shell ended: its exit code, once it has ended.
    pub fn exit_code(&self) -> Option<u32> {
        let mut child = self.child.lock().ok()?;
        // The read ends a moment before the process does.
        for _ in 0..20 {
            if let Ok(Some(status)) = child.try_wait() {
                return Some(status.exit_code());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    }

    /// The folder the shell is in now.
    pub fn cwd(&self) -> PathBuf {
        self.shell_pid
            .filter(|_| self.is_alive())
            .and_then(process::cwd)
            .unwrap_or_else(|| self.cwd.clone())
    }

    /// The name of the program in front of the shell, when one runs.
    pub fn running(&self) -> Option<String> {
        if !self.is_alive() {
            return None;
        }
        #[cfg(unix)]
        {
            let group = self.master.lock().ok()?.process_group_leader()?;
            let group = u32::try_from(group).ok()?;
            if Some(group) == self.shell_pid {
                return None;
            }
            process::name(group)
        }
        #[cfg(not(unix))]
        None
    }

    pub fn printed(&self) -> u64 {
        self.printed.load(Ordering::Relaxed)
    }

    /// Whether the bell rang since the last time this was asked.
    pub fn take_bell(&self) -> bool {
        self.parser
            .lock()
            .is_ok_and(|mut p| std::mem::take(&mut p.callbacks_mut().bell))
    }

    /// Resizes the pseudo-terminal and the screen, if the size changed.
    /// Whether it did.
    pub fn resize(&self, rows: u16, cols: u16) -> bool {
        let (rows, cols) = (rows.max(1), cols.max(2));
        let Ok(mut size) = self.size.lock() else {
            return false;
        };
        if *size == (rows, cols) {
            return false;
        }
        *size = (rows, cols);
        if let Ok(master) = self.master.lock() {
            let _ = master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
        if let Ok(mut parser) = self.parser.lock() {
            parser.set_size(nonzero(rows), nonzero(cols));
        }
        true
    }

    /// Reads the screen.
    pub fn with_parser<R>(&self, f: impl FnOnce(&Parser) -> R) -> Option<R> {
        self.parser.lock().ok().map(|parser| f(&parser))
    }

    /// Every line, history included, with the number of the first.
    pub fn lines(&self) -> (u64, Vec<Line>) {
        self.parser
            .lock()
            .map(|mut p| buffer::lines(&mut p))
            .unwrap_or_default()
    }

    /// Scrolls the history: positive goes up, towards older lines.
    pub fn scroll(&self, lines: i32) {
        if let Ok(mut parser) = self.parser.lock() {
            let screen = parser.screen_mut();
            let at = screen.scrollback() as i64 + i64::from(lines);
            screen.set_scrollback(at.max(0) as usize);
        }
    }

    /// Brings line `number` in view, in the middle if it was not.
    pub fn show_line(&self, number: u64) {
        if let Ok(mut parser) = self.parser.lock() {
            let top = buffer::top(&parser);
            let rows = u64::from(parser.screen().size().0.get());
            if number >= top && number < top + rows {
                return;
            }
            let offset = parser.screen().scrollback() as i64;
            let wanted = offset + top as i64 - number as i64 + (rows / 2) as i64;
            parser.screen_mut().set_scrollback(wanted.max(0) as usize);
        }
    }

    fn scroll_to_bottom(&self) {
        if let Ok(mut parser) = self.parser.lock() {
            if parser.screen().scrollback() > 0 {
                parser.screen_mut().set_scrollback(0);
            }
        }
    }

    /// Empties the screen and the history; the shell draws its prompt again.
    /// A full-screen program keeps its screen.
    pub fn clear(&self) {
        {
            let Ok(mut parser) = self.parser.lock() else {
                return;
            };
            if parser.screen().alternate_screen() {
                return;
            }
            parser.screen_mut().clear_scrollback();
            parser.process(b"\x1b[H\x1b[2J");
        }
        // Ctrl+L.
        self.write(b"\x0c");
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            // A shell already reaped gave its number back to the system:
            // it must not be signalled any more.
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            // The shell leads a group of its own: what it started (a dev
            // server) is asked to end too, and forced after a delay, not
            // left orphaned.
            #[cfg(unix)]
            let group = child.process_id().map(|pid| pid as i32);
            #[cfg(unix)]
            if let Some(id) = group {
                // SAFETY: a signal to a process group has no memory effect.
                unsafe { libc::killpg(id, libc::SIGTERM) };
            }
            let _ = child.kill();
            // Reaped: a dead shell is not left a zombie.
            let _ = child.wait();
            #[cfg(unix)]
            if let Some(id) = group {
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    // SAFETY: as above; nothing happens if the group is gone.
                    unsafe { libc::killpg(id, libc::SIGKILL) };
                });
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn bash(rows: u16, cols: u16) -> Arc<Session> {
        let mut command = CommandBuilder::new("bash");
        command.arg("--norc");
        command.arg("--noprofile");
        command.env("PS1", "$ ");
        command.cwd("/");
        Session::spawn_command(command, Path::new("/"), (rows, cols), SCROLLBACK).expect("bash")
    }

    pub fn wait_until(what: impl Fn() -> bool) -> bool {
        for _ in 0..200 {
            if what() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        false
    }

    pub fn text(session: &Session) -> String {
        let (first, lines) = session.lines();
        buffer::all_text(first, &lines)
    }

    pub fn wait_for(session: &Session, needle: &str) -> bool {
        wait_until(|| text(session).contains(needle))
    }

    #[cfg(unix)]
    #[test]
    fn closing_a_terminal_ends_what_its_shell_started() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pid");
        let mut command = CommandBuilder::new("sh");
        command.arg("-c");
        command.arg(format!("sleep 300 & echo $! > '{}'; wait", file.display()));
        let session = Session::spawn_command(command, dir.path(), (24, 80), SCROLLBACK).unwrap();
        let pid_of = || {
            std::fs::read_to_string(&file)
                .ok()
                .and_then(|t| t.trim().parse::<i32>().ok())
        };
        assert!(wait_until(|| pid_of().is_some()), "the shell started it");
        let pid = pid_of().unwrap();
        // SAFETY: signal 0 only tests that the process exists.
        let alive = || unsafe { libc::kill(pid, 0) } == 0;
        assert!(alive());
        drop(session);
        assert!(wait_until(|| !alive()), "it did not outlive the terminal");
    }

    /// A real shell in a real pseudo-terminal: what is typed comes back
    /// printed, a resize reaches the shell, and the shell's end is noticed.
    #[cfg(unix)]
    #[test]
    fn a_shell_runs_in_the_session() {
        let session = bash(24, 80);
        assert!(session.is_alive());
        session.write(b"echo hello-from-the-pty\n");
        assert!(wait_for(&session, "\nhello-from-the-pty"));

        assert!(session.resize(10, 40));
        assert!(!session.resize(10, 40));
        session.write(b"stty size\n");
        assert!(wait_for(&session, "10 40"));

        session.write(b"exit 3\n");
        assert!(wait_until(|| !session.is_alive()));
        assert_eq!(session.exit_code(), Some(3));
    }

    /// The folder and the program in front are those of now.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_folder_and_the_program_in_front_follow_the_shell() {
        let dir = tempfile::tempdir().unwrap();
        let session = bash(24, 80);
        session.write(format!("cd '{}'\n", dir.path().display()).as_bytes());
        let real = dir.path().canonicalize().unwrap();
        assert!(wait_until(|| session.cwd() == real), "{:?}", session.cwd());
        assert!(wait_until(|| session.running().is_none()));
        session.write(b"sleep 5\n");
        assert!(wait_until(|| session.running().as_deref() == Some("sleep")));
        session.write(b"\x03");
        assert!(wait_until(|| session.running().is_none()));
    }

    /// A program that does not read its input holds no one.
    #[cfg(unix)]
    #[test]
    fn a_large_paste_into_a_program_that_does_not_read_returns_at_once() {
        let mut command = CommandBuilder::new("sh");
        command.arg("-c");
        command.arg("stty raw -echo; echo ready; sleep 30");
        let session =
            Session::spawn_command(command, Path::new("/"), (10, 40), SCROLLBACK).unwrap();
        assert!(wait_for(&session, "ready"));
        let started = std::time::Instant::now();
        session.write(&vec![b'x'; 2_000_000]);
        session.write(b"more");
        assert!(started.elapsed() < std::time::Duration::from_millis(500));
        // And it can still be closed.
        drop(session);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    /// A program that asks where the cursor is gets the answer: the shell
    /// reads it from its input, and prints it.
    #[cfg(unix)]
    #[test]
    fn the_position_of_the_cursor_is_answered_to_a_program() {
        let session = bash(24, 80);
        session.write(b"printf '\\033[6n'; read -s -t 3 -d R reply; echo \"answer=${reply#*[}\"\n");
        assert!(wait_for(&session, "\nanswer="));
        assert!(wait_for(&session, ";"), "a row and a column");
        session.write(b"exit\n");
    }

    #[test]
    fn the_queries_of_a_program_have_answers() {
        let mut parser = new_parser(24, 80, 0);
        parser.process(b"abc");
        let reply = queries_answered(b"\x1b[6n\x1b[c", parser.screen());
        assert_eq!(reply, b"\x1b[1;4R\x1b[?1;2c");
        assert!(queries_answered(b"plain", parser.screen()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn clearing_empties_the_history_and_a_place_is_brought_in_view() {
        let session = bash(5, 40);
        session.write(b"seq 1 40; echo end-$((5+5))\n");
        assert!(wait_for(&session, "end-10"));
        let (first, lines) = session.lines();
        let at = first
            + lines
                .iter()
                .position(|l| l.cells.iter().map(|c| c.0).collect::<String>().trim() == "7")
                .expect("line 7") as u64;
        session.show_line(at);
        let shown = session.with_parser(|p| p.screen().contents()).unwrap();
        assert!(shown.lines().any(|l| l == "7"), "{shown}");
        session.clear();
        assert!(wait_until(|| !text(&session).contains("end-10")));
    }
}
