//! A terminal emulator on the server (libghostty-vt): it sees every byte a terminal's
//! programs write and every resize, in order, so it always holds the screen as the
//! terminal view shows it. Restores send its snapshot.
//!
//! Snapshots are libghostty-vt's binary format: the terminal view (ghostty-web, the same
//! library in WASM) restores them exactly, but only on the same library version
//! (`VERSION`). `format` writes the screen as text with escape sequences, which any
//! version can read back: what a new version starts from (see `screen`).


use std::ffi::c_void;
use std::ptr;

use anyhow::{bail, Result};
use ghostty_vt_sys as sys;

pub use sys::VERSION;

/// Unfinished escape sequence kept across writes and snapshots, in bytes. The terminal
/// view restores snapshots with this limit (ghostty-web `MAX_CONTINUATION_BYTES`).
const MAX_CONTINUATION_BYTES: usize = 1024 * 1024;
/// Memory for scrollback per terminal; the line limit (the project's scrollback) is
/// normally reached first.
const SCROLLBACK_MAX_BYTES: usize = 64 * 1024 * 1024;
/// Cell size reported to programs that ask for pixel sizes. The view's real cell size
/// isn't known here; this only matters for size reports.
const CELL_PX: (u32, u32) = (8, 16);

fn check(result: sys::GhosttyResult, what: &str) -> Result<()> {
    if result != sys::GHOSTTY_SUCCESS {
        bail!("libghostty-vt: {what} failed ({result})");
    }
    Ok(())
}

/// One terminal's screen. Not `Send`: libghostty-vt objects stay on the thread that
/// made them (see `screen`'s worker).
pub struct Screen {
    term: sys::GhosttyTerminal,
}

impl Screen {
    pub fn new(cols: u16, rows: u16, scrollback_lines: usize) -> Result<Self> {
        let mut term = ptr::null_mut();
        check(unsafe { sys::ghostty_terminal_new(ptr::null(), &mut term, cols.max(1), rows.max(1)) }, "terminal_new")?;
        let screen = Screen { term };
        screen.configure(scrollback_lines)?;
        Ok(screen)
    }

    /// Restore a screen from `encode` output of the same library version.
    pub fn decode(snapshot: &[u8], scrollback_lines: usize) -> Result<Self> {
        let mut decoder = ptr::null_mut();
        check(
            unsafe { sys::ghostty_snapshot_decoder_new_buf(ptr::null(), &mut decoder, snapshot.as_ptr(), snapshot.len()) },
            "snapshot_decoder_new",
        )?;
        let decoded = (|| {
            let max = MAX_CONTINUATION_BYTES;
            let yes = true;
            unsafe {
                check(
                    sys::ghostty_snapshot_decoder_set(
                        decoder,
                        sys::GHOSTTY_SNAPSHOT_DECODER_OPT_MAX_CONTINUATION_BYTES,
                        &max as *const usize as *const c_void,
                    ),
                    "snapshot_decoder_set",
                )?;
                check(
                    sys::ghostty_snapshot_decoder_set(
                        decoder,
                        sys::GHOSTTY_SNAPSHOT_DECODER_OPT_RETAIN_CONTINUATION,
                        &yes as *const bool as *const c_void,
                    ),
                    "snapshot_decoder_set",
                )?;
                check(
                    sys::ghostty_snapshot_decoder_set(
                        decoder,
                        sys::GHOSTTY_SNAPSHOT_DECODER_OPT_COMPRESS_HISTORY,
                        &yes as *const bool as *const c_void,
                    ),
                    "snapshot_decoder_set",
                )?;
                let mut term = ptr::null_mut();
                check(sys::ghostty_snapshot_decoder_decode(decoder, &mut term), "snapshot_decode")?;
                Ok::<_, anyhow::Error>(term)
            }
        })();
        unsafe { sys::ghostty_snapshot_decoder_free(decoder) };
        let screen = Screen { term: decoded? };
        screen.configure(scrollback_lines)?;
        Ok(screen)
    }

    fn configure(&self, scrollback_lines: usize) -> Result<()> {
        let set = |option, value: usize, what| {
            check(
                unsafe { sys::ghostty_terminal_set(self.term, option, &value as *const usize as *const c_void) },
                what,
            )
        };
        set(sys::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES, SCROLLBACK_MAX_BYTES, "set scrollback bytes")?;
        set(sys::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES, scrollback_lines, "set scrollback lines")?;
        set(sys::GHOSTTY_TERMINAL_OPT_CONTINUATION_MAX_BYTES, MAX_CONTINUATION_BYTES, "set continuation bytes")
    }

    /// Output of the terminal's programs.
    pub fn write(&mut self, data: &[u8]) {
        unsafe { sys::ghostty_terminal_vt_write(self.term, data.as_ptr(), data.len()) };
    }

    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<()> {
        if (cols, rows) == self.size() {
            return Ok(());
        }
        check(
            unsafe { sys::ghostty_terminal_resize(self.term, cols.max(1), rows.max(1), CELL_PX.0, CELL_PX.1) },
            "terminal_resize",
        )
    }

    pub fn size(&self) -> (u16, u16) {
        let (mut cols, mut rows) = (0u16, 0u16);
        unsafe {
            sys::ghostty_terminal_get(self.term, sys::GHOSTTY_TERMINAL_DATA_COLS, &mut cols as *mut u16 as *mut c_void);
            sys::ghostty_terminal_get(self.term, sys::GHOSTTY_TERMINAL_DATA_ROWS, &mut rows as *mut u16 as *mut c_void);
        }
        (cols, rows)
    }

    /// The whole state: screens, scrollback, cursor, modes, unfinished input.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let (mut data, mut len) = (ptr::null_mut(), 0usize);
        check(
            unsafe { sys::ghostty_snapshot_encode_alloc(self.term, ptr::null(), &mut data, &mut len) },
            "snapshot_encode",
        )?;
        Ok(take_alloc(data, len))
    }

    /// The active screen with its scrollback, as text (`vt`: with escape sequences that
    /// recreate its styles, cursor and modes on another terminal; long lines unwrapped).
    pub fn format(&self, vt: bool) -> Result<String> {
        let mut formatter = ptr::null_mut();
        check(unsafe { sys::ghostty_formatter_terminal_new(ptr::null(), &mut formatter, self.term) }, "formatter_new")?;
        let result = (|| unsafe {
            if vt {
                let emit = sys::GHOSTTY_FORMATTER_FORMAT_VT;
                let unwrap = true;
                // Colours come from the view's theme.
                let extras = sys::GHOSTTY_FORMATTER_EXTRAS_ALL & !sys::GHOSTTY_FORMATTER_EXTRA_PALETTE;
                check(
                    sys::ghostty_formatter_set(formatter, sys::GHOSTTY_FORMATTER_OPT_EMIT, &emit as *const i32 as *const c_void),
                    "formatter_set",
                )?;
                check(
                    sys::ghostty_formatter_set(formatter, sys::GHOSTTY_FORMATTER_OPT_UNWRAP, &unwrap as *const bool as *const c_void),
                    "formatter_set",
                )?;
                check(
                    sys::ghostty_formatter_set(formatter, sys::GHOSTTY_FORMATTER_OPT_EXTRAS, &extras as *const u32 as *const c_void),
                    "formatter_set",
                )?;
            }
            let (mut data, mut len) = (ptr::null_mut(), 0usize);
            check(sys::ghostty_formatter_format_alloc(formatter, ptr::null(), &mut data, &mut len), "format")?;
            Ok(String::from_utf8_lossy(&take_alloc(data, len)).into_owned())
        })();
        unsafe { sys::ghostty_formatter_free(formatter) };
        result
    }
}

/// A command the shell integration marked (OSC 133), by row: 0 is the oldest row of
/// the scrollback.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandRows {
    /// Where its prompt starts.
    pub prompt: u32,
    /// Where its output starts; None if it printed nothing (yet).
    pub output: Option<u32>,
    /// Its output's last row ends with zsh's PROMPT_SP marker (`%`, or `#` for root, then
    /// spaces to the right margin): output that didn't end in a newline. Not output.
    pub eol_mark: bool,
}

/// What `commands_from_rows` needs to know about a row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowFacts {
    /// `GHOSTTY_ROW_SEMANTIC_*`: a prompt starts on it, or continues on it.
    pub prompt: i32,
    /// It continues the row above (text wrapped at the right margin).
    pub wrap_continuation: bool,
    /// `GHOSTTY_CELL_SEMANTIC_*` of its first cell (blank cells count as output).
    pub first_content: i32,
    /// Something was written in its first cell.
    pub first_written: bool,
}

/// The commands in a screen's rows (oldest first). `eol_mark(y)`: row `y` ends with
/// zsh's PROMPT_SP marker; asked only of the last row before a prompt.
///
/// A command starts where a row is marked as a prompt (OSC 133 A). Its output starts at
/// the first row after that which starts with output (after OSC 133 C). Shells that
/// don't mark output (macOS's bash 3.2) leave everything after the prompt marked as
/// prompt: there output starts on the first row below the prompt and the command typed
/// at it, so a command that printed nothing looks like an empty Enter press.
pub fn commands_from_rows(rows: &[RowFacts], eol_mark: impl Fn(u32) -> bool) -> Vec<CommandRows> {
    let is_prompt = |r: &RowFacts| r.prompt == sys::GHOSTTY_ROW_SEMANTIC_PROMPT;
    let Some(first_prompt) = rows.iter().position(is_prompt) else { return Vec::new() };
    let marks_output = rows[first_prompt..].iter().any(|r| {
        r.prompt == sys::GHOSTTY_ROW_SEMANTIC_NONE && r.first_written && r.first_content == sys::GHOSTTY_CELL_SEMANTIC_OUTPUT
    });
    let mut commands: Vec<CommandRows> = Vec::new();
    for (y, row) in rows.iter().enumerate().skip(first_prompt) {
        let y = y as u32;
        if is_prompt(row) {
            commands.push(CommandRows { prompt: y, output: None, eol_mark: false });
            continue;
        }
        let Some(last) = commands.last_mut().filter(|c| c.output.is_none()) else { continue };
        let starts_output = if marks_output {
            row.prompt == sys::GHOSTTY_ROW_SEMANTIC_NONE && row.first_content == sys::GHOSTTY_CELL_SEMANTIC_OUTPUT
        } else {
            !row.wrap_continuation
        };
        if starts_output {
            last.output = Some(y);
        }
    }
    let next_prompts: Vec<u32> = commands.iter().skip(1).map(|c| c.prompt).collect();
    for (command, next) in commands.iter_mut().zip(next_prompts) {
        command.eol_mark = command.output.is_some_and(|output| output < next) && eol_mark(next - 1);
    }
    commands
}

/// Whether the text of a row's cells (`'\0'`: nothing written) ends with zsh's PROMPT_SP
/// marker: `%` or `#`, then spaces written up to the right margin.
pub fn ends_with_eol_mark(cells: impl DoubleEndedIterator<Item = char>) -> bool {
    let mut from_right = cells.rev();
    if from_right.next() != Some(' ') {
        return false;
    }
    matches!(from_right.find(|&c| c != ' '), Some('%' | '#'))
}

impl Screen {
    fn total_rows(&self) -> usize {
        let mut total = 0usize;
        unsafe {
            sys::ghostty_terminal_get(self.term, sys::GHOSTTY_TERMINAL_DATA_TOTAL_ROWS, &mut total as *mut usize as *mut c_void)
        };
        total
    }

    fn on_alternate_screen(&self) -> bool {
        let mut screen = sys::GHOSTTY_TERMINAL_SCREEN_PRIMARY;
        unsafe {
            sys::ghostty_terminal_get(self.term, sys::GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN, &mut screen as *mut i32 as *mut c_void)
        };
        screen == sys::GHOSTTY_TERMINAL_SCREEN_ALTERNATE
    }

    /// The row and cell at (`x`, `y`), counting rows from the oldest in the scrollback.
    fn cell_at(&self, x: u16, y: u32) -> Option<(sys::GhosttyRow, sys::GhosttyCell)> {
        let point = sys::GhosttyPoint {
            tag: sys::GHOSTTY_POINT_TAG_SCREEN,
            value: sys::GhosttyPointValue { coordinate: sys::GhosttyPointCoordinate { x, y } },
        };
        let mut grid_ref = sys::GhosttyGridRef { node: ptr::null_mut(), x: 0, y: 0 };
        let (mut row, mut cell) = (0u64, 0u64);
        unsafe {
            (sys::ghostty_terminal_grid_ref(self.term, point, &mut grid_ref) == sys::GHOSTTY_SUCCESS
                && sys::ghostty_grid_ref_row(&grid_ref, &mut row) == sys::GHOSTTY_SUCCESS
                && sys::ghostty_grid_ref_cell(&grid_ref, &mut cell) == sys::GHOSTTY_SUCCESS)
                .then_some((row, cell))
        }
    }

    fn codepoint(cell: sys::GhosttyCell) -> char {
        let mut codepoint = 0u32;
        unsafe { sys::ghostty_cell_get(cell, sys::GHOSTTY_CELL_DATA_CODEPOINT, &mut codepoint as *mut u32 as *mut c_void) };
        char::from_u32(codepoint).unwrap_or('\0')
    }

    fn row_facts(&self, y: u32) -> Option<RowFacts> {
        let (row, cell) = self.cell_at(0, y)?;
        let (mut prompt, mut wrap_continuation, mut first_content) = (0i32, false, 0i32);
        unsafe {
            sys::ghostty_row_get(row, sys::GHOSTTY_ROW_DATA_SEMANTIC_PROMPT, &mut prompt as *mut i32 as *mut c_void);
            sys::ghostty_row_get(
                row,
                sys::GHOSTTY_ROW_DATA_WRAP_CONTINUATION,
                &mut wrap_continuation as *mut bool as *mut c_void,
            );
            sys::ghostty_cell_get(cell, sys::GHOSTTY_CELL_DATA_SEMANTIC_CONTENT, &mut first_content as *mut i32 as *mut c_void);
        }
        Some(RowFacts { prompt, wrap_continuation, first_content, first_written: Self::codepoint(cell) != '\0' })
    }

    fn row_ends_with_eol_mark(&self, y: u32) -> bool {
        let cols = self.size().0;
        let cells: Vec<char> = (0..cols).map(|x| self.cell_at(x, y).map_or('\0', |(_, cell)| Self::codepoint(cell))).collect();
        ends_with_eol_mark(cells.into_iter())
    }

    /// The commands on the screen and its scrollback (none on the alternate screen, where
    /// full-screen programs draw), and the number of rows. Ghostty keeps the shell
    /// integration's marks on the rows, through scrolling, reflow and snapshots.
    pub fn commands(&self) -> (Vec<CommandRows>, u32) {
        let total = self.total_rows() as u32;
        if self.on_alternate_screen() {
            return (Vec::new(), total);
        }
        // Rows below the cursor haven't been written: blank cells count as output.
        let mut cursor_y = 0u16;
        unsafe {
            sys::ghostty_terminal_get(self.term, sys::GHOSTTY_TERMINAL_DATA_CURSOR_Y, &mut cursor_y as *mut u16 as *mut c_void)
        };
        let rows_written = (total.saturating_sub(self.size().1 as u32) + cursor_y as u32 + 1).min(total);
        // A row that can't be read ends the list: rows are numbered by position.
        let rows: Vec<RowFacts> = (0..rows_written).map_while(|y| self.row_facts(y)).collect();
        (commands_from_rows(&rows, |y| self.row_ends_with_eol_mark(y)), total)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        unsafe { sys::ghostty_terminal_free(self.term) };
    }
}

/// Copy and free a buffer the library allocated with the default allocator.
fn take_alloc(data: *mut u8, len: usize) -> Vec<u8> {
    if data.is_null() {
        return Vec::new();
    }
    let bytes = unsafe { std::slice::from_raw_parts(data, len) }.to_vec();
    unsafe { sys::ghostty_free(ptr::null(), data, len) };
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(screen: &Screen) -> String {
        screen.format(false).unwrap()
    }

    /// An inline interface on the normal screen, the way Claude Code draws: a status
    /// area at the bottom, redrawn by moving the cursor up over it and erasing lines.
    fn draw_status(screen: &mut Screen, lines_drawn_before: usize, status: &[&str]) {
        let mut out = String::new();
        for _ in 0..lines_drawn_before {
            out.push_str("\x1b[1A\x1b[2K");
        }
        out.push('\r');
        for line in status {
            out.push_str(line);
            out.push_str("\r\n");
        }
        screen.write(out.as_bytes());
    }

    #[test]
    fn redraws_across_resizes_leave_one_frame() {
        let mut screen = Screen::new(80, 10, 1000).unwrap();
        screen.write(b"$ claude\r\n");
        draw_status(&mut screen, 0, &["* Thinking...", "> prompt"]);
        // The window narrows: the program redraws for the new width.
        screen.resize(40, 10).unwrap();
        draw_status(&mut screen, 2, &["* Working...", "> prompt"]);
        screen.resize(100, 10).unwrap();
        draw_status(&mut screen, 2, &["* Done", "> prompt"]);
        let text = text(&screen);
        assert!(text.contains("* Done"), "{text:?}");
        assert!(!text.contains("Thinking") && !text.contains("Working"), "stale frames left: {text:?}");
        assert_eq!(text.matches("> prompt").count(), 1, "{text:?}");
    }

    /// What zsh prints for a prompt: back to the line start, erase below, the prompt.
    const PROMPT: &str = "\r\x1b[J$ ";

    #[test]
    fn a_new_process_keeps_a_killed_inline_programs_output() {
        use crate::ws::routes::terminal::FRESH_PROCESS_RESET;
        let mut screen = Screen::new(40, 10, 100).unwrap();
        // Claude Code saves the cursor when it starts, then draws below it and is
        // killed (the app quit) with its cursor in its input box, above its status.
        screen.write(b"$ claude\r\n\x1b7\x1b[r\x1b8reply\r\n> input\r\nstatus\x1b[1A\r\x1b[2C");
        screen.write(FRESH_PROCESS_RESET.as_bytes());
        screen.write(PROMPT.as_bytes());
        assert_eq!(text(&screen).trim_end(), "$ claude\nreply\n$");
    }

    #[test]
    fn a_new_process_starts_where_a_killed_full_screen_program_started() {
        use crate::ws::routes::terminal::FRESH_PROCESS_RESET;
        let mut screen = Screen::new(40, 10, 100).unwrap();
        // vim killed on the alternate screen with its cursor at the bottom.
        screen.write(b"$ vim\r\n\x1b[?1049h\x1b[2J\x1b[Hfile\x1b[10;1H~");
        screen.write(FRESH_PROCESS_RESET.as_bytes());
        screen.write(PROMPT.as_bytes());
        assert_eq!(text(&screen).trim_end(), "$ vim\n$");
    }

    #[test]
    fn a_new_process_gets_legacy_keys_after_a_killed_kitty_program() {
        use crate::ws::routes::terminal::FRESH_PROCESS_RESET;
        // The VT export restores the kitty keyboard flags (`CSI = flags ; 1 u`) when set.
        let kitty = |screen: &Screen| screen.format(true).unwrap().contains("\x1b[=");
        let mut screen = Screen::new(40, 10, 100).unwrap();
        screen.write(b"$ claude\r\n");
        assert!(!kitty(&screen));
        // Claude Code pushes kitty keyboard flags and is killed before popping them; the
        // view would then encode keys for the kitty protocol (Option+Left as
        // `ESC [1;3D`, which shells type as D).
        screen.write(b"\x1b[>1u\x1b[>3u");
        assert!(kitty(&screen));
        screen.write(FRESH_PROCESS_RESET.as_bytes());
        screen.write(PROMPT.as_bytes());
        assert!(!kitty(&screen));
    }

    #[test]
    fn snapshots_round_trip() {
        let mut screen = Screen::new(30, 5, 1000).unwrap();
        for i in 0..20 {
            screen.write(format!("line {i} \x1b[1;31mred\x1b[0m\r\n").as_bytes());
        }
        // Unfinished escape sequence at the end survives too.
        screen.write(b"tail \x1b[1;3");
        let snapshot = screen.encode().unwrap();
        let mut restored = Screen::decode(&snapshot, 1000).unwrap();
        assert_eq!(restored.size(), (30, 5));
        assert_eq!(text(&restored), text(&screen));
        assert!(text(&restored).contains("line 0"), "scrollback kept");
        // Finishing the sequence after the restore applies it.
        restored.write(b"2mgreen");
        screen.write(b"2mgreen");
        assert_eq!(restored.format(true).unwrap(), screen.format(true).unwrap());
    }

    #[test]
    fn scrollback_is_limited_by_lines() {
        let mut screen = Screen::new(20, 5, 100).unwrap();
        for i in 0..5000 {
            screen.write(format!("{i}\r\n").as_bytes());
        }
        let text = text(&screen);
        assert!(text.contains("4999"));
        assert!(!text.contains("\n10\n"), "old lines pruned");
    }

    #[test]
    fn commands_from_shell_marks() {
        let mut screen = Screen::new(40, 10, 1000).unwrap();
        // What the shell integration prints (pty/shell_integration.rs): prompt start (A),
        // then the typed command, output start (C), output, end (D).
        let prompt = "\x1b]133;A\x07$ \x1b]133;B\x07";
        screen.write(format!("{prompt}ls\r\n\x1b]133;C\x07a\r\nb\r\n\x1b]133;D;0\x07").as_bytes());
        screen.write(format!("{prompt}true\r\n\x1b]133;C\x07\x1b]133;D;0\x07").as_bytes());
        screen.write(prompt.as_bytes());
        let (commands, total) = screen.commands();
        assert_eq!(
            commands,
            vec![
                CommandRows { prompt: 0, output: Some(1), eol_mark: false },
                CommandRows { prompt: 3, output: None, eol_mark: false },
                CommandRows { prompt: 4, output: None, eol_mark: false },
            ]
        );
        assert_eq!(total, 10);
        // Kept in snapshots.
        let restored = Screen::decode(&screen.encode().unwrap(), 1000).unwrap();
        assert_eq!(restored.commands().0, commands);
        // None on the alternate screen.
        screen.write(b"\x1b[?1049h");
        assert!(screen.commands().0.is_empty());
    }

    /// `(prompt, output, eol_mark)` of the commands on a 20×10 screen after `bytes`.
    fn commands_after(bytes: &[u8]) -> Vec<(u32, Option<u32>, bool)> {
        let mut screen = Screen::new(20, 10, 100).unwrap();
        screen.write(bytes);
        screen.commands().0.into_iter().map(|c| (c.prompt, c.output, c.eol_mark)).collect()
    }

    // What shells print with the hooks from pty/shell_integration.rs, recorded on a
    // 20-column terminal, for `printf foo` (no newline at the end), `echo 100%`, and the
    // prompt after them.

    #[test]
    fn zsh_marks_output_without_a_newline_with_its_prompt_sp_marker() {
        let sp = "\x1b[1m\x1b[7m%\x1b[27m\x1b[1m\x1b[0m                   \r \r";
        let prompt = "\x1b]133;A\x07\r\x1b[0m\x1b[27m\x1b[24m\x1b[J$ \x1b[K";
        let zsh = format!(
            "{sp}{prompt}\x1b[?2004hp\x08printf foo\x1b[?2004l\r\r\n\x1b]133;C\x07foo{sp}\x1b]133;D;0\x07{prompt}\
             \x1b[?2004he\x08echo 100%\x1b[?2004l\r\r\n\x1b]133;C\x07100%\r\n{sp}\x1b]133;D;0\x07{prompt}"
        );
        // `foo%` and spaces on row 1: the `%` is the marker. `100%` ended in a newline.
        assert_eq!(commands_after(zsh.as_bytes()), vec![(0, Some(1), true), (2, Some(3), false), (4, None, false)]);
    }

    #[test]
    fn bash_output_without_a_newline_ends_before_the_prompt() {
        let bash = "\x1b]133;D;0\x07\x1b]133;A\x07\x1b[?2004h$ printf foo\r\n\x1b[?2004l\r\x1b]133;C\x07foo\
                    \x1b]133;D;0\x07\x1b]133;A\x07\x1b[?2004h$ echo 100%\r\n\x1b[?2004l\r\x1b]133;C\x07100%\r\n\
                    \x1b]133;D;0\x07\x1b]133;A\x07\x1b[?2004h$ ";
        // The prompt after `foo` starts a new row (libghostty-vt moves it there).
        assert_eq!(commands_after(bash.as_bytes()), vec![(0, Some(1), false), (2, Some(3), false), (4, None, false)]);
    }

    #[test]
    fn bash_3_without_output_marks() {
        // macOS's bash 3.2 has no PS0, so no output marks: after the prompt mark, the
        // command and its output are all marked as prompt.
        let bash = "\x1b]133;D;0\x07\x1b]133;A\x07$ printf foo\r\nfoo\x1b]133;D;0\x07\x1b]133;A\x07$ echo 100%\r\n\
                    100%\r\n\x1b]133;D;0\x07\x1b]133;A\x07$ \r\n\x1b]133;D;0\x07\x1b]133;A\x07$ ";
        // The last but one is an empty Enter press.
        assert_eq!(
            commands_after(bash.as_bytes()),
            vec![(0, Some(1), false), (2, Some(3), false), (4, None, false), (5, None, false)]
        );
        // A command typed past the right margin: its output starts below where it wraps.
        let long = format!("\x1b]133;A\x07$ echo {}\r\nhi\r\n\x1b]133;D;0\x07\x1b]133;A\x07$ ", "x".repeat(20));
        assert_eq!(commands_after(long.as_bytes()), vec![(0, Some(2), false), (3, None, false)]);
    }

    fn row(prompt: i32, content: i32, written: bool) -> RowFacts {
        RowFacts { prompt, wrap_continuation: false, first_content: content, first_written: written }
    }

    #[test]
    fn commands_from_rows_rules() {
        use sys::{
            GHOSTTY_CELL_SEMANTIC_OUTPUT as OUT, GHOSTTY_CELL_SEMANTIC_PROMPT as P, GHOSTTY_ROW_SEMANTIC_NONE as NONE,
            GHOSTTY_ROW_SEMANTIC_PROMPT as PROMPT, GHOSTTY_ROW_SEMANTIC_PROMPT_CONTINUATION as CONT,
        };
        let no_mark = |_| false;
        // No prompt at all: no commands (output before the first prompt isn't one).
        assert_eq!(commands_from_rows(&[row(NONE, OUT, true)], no_mark), vec![]);
        // A two-line prompt: its second line isn't output.
        let rows = [row(NONE, OUT, true), row(PROMPT, P, true), row(CONT, P, true), row(NONE, OUT, true), row(PROMPT, P, true)];
        let commands = commands_from_rows(&rows, no_mark);
        assert_eq!(commands.iter().map(|c| (c.prompt, c.output)).collect::<Vec<_>>(), vec![(1, Some(3)), (4, None)]);
        // The marker is looked for on the row before the next prompt only, and only when
        // the command has output.
        let rows = [row(PROMPT, P, true), row(NONE, OUT, true), row(NONE, OUT, true), row(PROMPT, P, true), row(PROMPT, P, true)];
        let commands = commands_from_rows(&rows, |y| {
            assert_eq!(y, 2, "asked about row {y}");
            true
        });
        assert_eq!(commands.iter().map(|c| c.eol_mark).collect::<Vec<_>>(), vec![true, false, false]);
    }

    #[test]
    fn eol_marks() {
        let cells = |s: &str| s.chars().collect::<Vec<_>>().into_iter();
        assert!(ends_with_eol_mark(cells("foo%      ")));
        assert!(ends_with_eol_mark(cells("#         ")));
        // Not written up to the margin, or no marker before the spaces.
        assert!(!ends_with_eol_mark(cells("100%\0\0\0\0\0\0")));
        assert!(!ends_with_eol_mark(cells("100%")));
        assert!(!ends_with_eol_mark(cells("foo       ")));
        assert!(!ends_with_eol_mark(cells("")));
    }

    #[test]
    fn rejects_garbage_snapshots() {
        assert!(Screen::decode(b"not a snapshot", 100).is_err());
    }
}

