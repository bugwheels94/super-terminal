//! A terminal emulator on the server (libghostty-vt): it sees every byte a terminal's
//! programs write and every resize, in order, so it always holds the screen as the
//! terminal view shows it. Restores send its snapshot instead of replaying raw output,
//! which is only right if the replay goes through the same sizes at the same points and
//! starts at the start (see `ws::routes::terminal`, `SIZE_MARKER_PREFIX`).
//!
//! Snapshots are libghostty-vt's binary format: the terminal view (ghostty-web, the same
//! library in WASM) restores them exactly, but only on the same library version
//! (`VERSION`).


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
/// made them (see `thread`).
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
    /// For tests: views restore from `encode` snapshots.
    #[cfg(test)]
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
pub struct CommandRows {
    /// Where its prompt starts.
    pub prompt: u32,
    /// Where its output starts; None if it printed nothing (yet).
    pub output: Option<u32>,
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

    /// The row's prompt state and the semantic content of its first cell.
    fn row_semantics(&self, y: u32) -> Option<(i32, i32)> {
        let point = sys::GhosttyPoint {
            tag: sys::GHOSTTY_POINT_TAG_SCREEN,
            value: sys::GhosttyPointValue { coordinate: sys::GhosttyPointCoordinate { x: 0, y } },
        };
        let mut grid_ref = sys::GhosttyGridRef { node: ptr::null_mut(), x: 0, y: 0 };
        let (mut row, mut cell) = (0u64, 0u64);
        let (mut prompt, mut content) = (0i32, 0i32);
        unsafe {
            if sys::ghostty_terminal_grid_ref(self.term, point, &mut grid_ref) != sys::GHOSTTY_SUCCESS
                || sys::ghostty_grid_ref_row(&grid_ref, &mut row) != sys::GHOSTTY_SUCCESS
                || sys::ghostty_grid_ref_cell(&grid_ref, &mut cell) != sys::GHOSTTY_SUCCESS
            {
                return None;
            }
            sys::ghostty_row_get(row, sys::GHOSTTY_ROW_DATA_SEMANTIC_PROMPT, &mut prompt as *mut i32 as *mut c_void);
            sys::ghostty_cell_get(cell, sys::GHOSTTY_CELL_DATA_SEMANTIC_CONTENT, &mut content as *mut i32 as *mut c_void);
        }
        Some((prompt, content))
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
        let last_written = (total - self.size().1 as u32 + cursor_y as u32).min(total.saturating_sub(1));
        let mut commands: Vec<CommandRows> = Vec::new();
        for y in 0..=last_written {
            let Some((prompt, content)) = self.row_semantics(y) else { continue };
            match prompt {
                sys::GHOSTTY_ROW_SEMANTIC_PROMPT => commands.push(CommandRows { prompt: y, output: None }),
                sys::GHOSTTY_ROW_SEMANTIC_PROMPT_CONTINUATION => {}
                _ => {
                    // The first row after the prompt (and the command typed at it) that
                    // starts with output.
                    if let Some(last) = commands.last_mut().filter(|c| c.output.is_none()) {
                        if content == sys::GHOSTTY_CELL_SEMANTIC_OUTPUT {
                            last.output = Some(y);
                        }
                    }
                }
            }
        }
        (commands, total)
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
                CommandRows { prompt: 0, output: Some(1) },
                CommandRows { prompt: 3, output: None },
                CommandRows { prompt: 4, output: None },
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

    #[test]
    fn rejects_garbage_snapshots() {
        assert!(Screen::decode(b"not a snapshot", 100).is_err());
    }
}
