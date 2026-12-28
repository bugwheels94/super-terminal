//! The parts of libghostty-vt's C API (`include/ghostty/vt/*.h` in the release tarball)
//! that super-terminal uses. Written by hand against the pinned release (see build.rs);
//! check the headers when bumping it. The ABI is stable within a major version.
#![allow(non_camel_case_types)]

#[cfg(test)]
mod layout {
    // Sizes from the C headers (64-bit): a check that the repr(C) types match.
    #[test]
    fn struct_sizes() {
        use std::mem::size_of;
        assert_eq!(size_of::<super::GhosttyPointCoordinate>(), 8);
        assert_eq!(size_of::<super::GhosttyPoint>(), 24);
        assert_eq!(size_of::<super::GhosttyGridRef>(), 16);
    }
}

use std::ffi::{c_int, c_void};

/// Version of the libghostty-vt linked in, e.g. "1.1.0". Snapshots restore only on the
/// same version.
pub const VERSION: &str = env!("GHOSTTY_VT_VERSION");

pub type GhosttyResult = c_int;
pub const GHOSTTY_SUCCESS: GhosttyResult = 0;

/// `const GhosttyAllocator*`: always null here (the library's default allocator).
pub type GhosttyAllocator = c_void;
pub type GhosttyTerminal = *mut c_void;
pub type GhosttyFormatter = *mut c_void;
pub type GhosttySnapshotDecoder = *mut c_void;

// GhosttyTerminalOption
pub const GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES: c_int = 28; // size_t*
pub const GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES: c_int = 29; // size_t*
pub const GHOSTTY_TERMINAL_OPT_CONTINUATION_MAX_BYTES: c_int = 32; // size_t*

// GhosttyTerminalData
pub const GHOSTTY_TERMINAL_DATA_COLS: c_int = 1; // uint16_t*
pub const GHOSTTY_TERMINAL_DATA_ROWS: c_int = 2; // uint16_t*
pub const GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN: c_int = 6; // GhosttyTerminalScreen*
pub const GHOSTTY_TERMINAL_DATA_CURSOR_Y: c_int = 4; // uint16_t*
pub const GHOSTTY_TERMINAL_DATA_TOTAL_ROWS: c_int = 14; // size_t*
pub const GHOSTTY_TERMINAL_DATA_SCROLLBACK_ROWS: c_int = 15; // size_t*

// GhosttyTerminalScreen
pub const GHOSTTY_TERMINAL_SCREEN_PRIMARY: c_int = 0;
pub const GHOSTTY_TERMINAL_SCREEN_ALTERNATE: c_int = 1;

// GhosttyPointTag
pub const GHOSTTY_POINT_TAG_SCREEN: c_int = 2;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyPointCoordinate {
    pub x: u16,
    pub y: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union GhosttyPointValue {
    pub coordinate: GhosttyPointCoordinate,
    pub _padding: [u64; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyPoint {
    pub tag: c_int,
    pub value: GhosttyPointValue,
}

#[repr(C)]
pub struct GhosttyGridRef {
    pub node: *mut c_void,
    pub x: u16,
    pub y: u16,
}

pub type GhosttyRow = u64;
pub type GhosttyCell = u64;

// GhosttyRowData
pub const GHOSTTY_ROW_DATA_WRAP_CONTINUATION: c_int = 2; // bool*
pub const GHOSTTY_ROW_DATA_SEMANTIC_PROMPT: c_int = 6; // GhosttyRowSemanticPrompt*
// GhosttyRowSemanticPrompt
pub const GHOSTTY_ROW_SEMANTIC_NONE: c_int = 0;
pub const GHOSTTY_ROW_SEMANTIC_PROMPT: c_int = 1;
pub const GHOSTTY_ROW_SEMANTIC_PROMPT_CONTINUATION: c_int = 2;

// GhosttyCellData
pub const GHOSTTY_CELL_DATA_CODEPOINT: c_int = 1; // uint32_t*
pub const GHOSTTY_CELL_DATA_SEMANTIC_CONTENT: c_int = 9; // GhosttyCellSemanticContent*
// GhosttyCellSemanticContent
pub const GHOSTTY_CELL_SEMANTIC_OUTPUT: c_int = 0;
pub const GHOSTTY_CELL_SEMANTIC_INPUT: c_int = 1;
pub const GHOSTTY_CELL_SEMANTIC_PROMPT: c_int = 2;

// GhosttyFormatterOption
pub const GHOSTTY_FORMATTER_OPT_EMIT: c_int = 1; // GhosttyFormatterFormat*
pub const GHOSTTY_FORMATTER_OPT_UNWRAP: c_int = 2; // bool*
pub const GHOSTTY_FORMATTER_OPT_TRIM: c_int = 3; // bool*
pub const GHOSTTY_FORMATTER_OPT_EXTRAS: c_int = 5; // GhosttyFormatterExtras* (uint32_t)

// GhosttyFormatterFormat
pub const GHOSTTY_FORMATTER_FORMAT_PLAIN: c_int = 0;
pub const GHOSTTY_FORMATTER_FORMAT_VT: c_int = 1;

// GhosttyFormatterExtras
pub const GHOSTTY_FORMATTER_EXTRA_PALETTE: u32 = 1 << 0;
pub const GHOSTTY_FORMATTER_EXTRAS_ALL: u32 = 0xFFF;

// GhosttySnapshotDecoderOption
pub const GHOSTTY_SNAPSHOT_DECODER_OPT_MAX_CONTINUATION_BYTES: c_int = 1; // size_t*
pub const GHOSTTY_SNAPSHOT_DECODER_OPT_RETAIN_CONTINUATION: c_int = 2; // bool*
pub const GHOSTTY_SNAPSHOT_DECODER_OPT_COMPRESS_HISTORY: c_int = 3; // bool*

extern "C" {
    pub fn ghostty_terminal_new(
        allocator: *const GhosttyAllocator,
        terminal: *mut GhosttyTerminal,
        cols: u16,
        rows: u16,
    ) -> GhosttyResult;
    pub fn ghostty_terminal_free(terminal: GhosttyTerminal);
    pub fn ghostty_terminal_resize(
        terminal: GhosttyTerminal,
        cols: u16,
        rows: u16,
        cell_width_px: u32,
        cell_height_px: u32,
    ) -> GhosttyResult;
    pub fn ghostty_terminal_set(terminal: GhosttyTerminal, option: c_int, value: *const c_void) -> GhosttyResult;
    pub fn ghostty_terminal_get(terminal: GhosttyTerminal, data: c_int, out: *mut c_void) -> GhosttyResult;
    pub fn ghostty_terminal_vt_write(terminal: GhosttyTerminal, data: *const u8, len: usize);

    pub fn ghostty_formatter_terminal_new(
        allocator: *const GhosttyAllocator,
        formatter: *mut GhosttyFormatter,
        terminal: GhosttyTerminal,
    ) -> GhosttyResult;
    pub fn ghostty_formatter_set(formatter: GhosttyFormatter, option: c_int, value: *const c_void) -> GhosttyResult;
    pub fn ghostty_formatter_format_alloc(
        formatter: GhosttyFormatter,
        allocator: *const GhosttyAllocator,
        out_ptr: *mut *mut u8,
        out_len: *mut usize,
    ) -> GhosttyResult;
    pub fn ghostty_formatter_free(formatter: GhosttyFormatter);

    pub fn ghostty_snapshot_encode_alloc(
        terminal: GhosttyTerminal,
        allocator: *const GhosttyAllocator,
        out_ptr: *mut *mut u8,
        out_len: *mut usize,
    ) -> GhosttyResult;
    pub fn ghostty_snapshot_decoder_new_buf(
        allocator: *const GhosttyAllocator,
        decoder: *mut GhosttySnapshotDecoder,
        ptr: *const u8,
        len: usize,
    ) -> GhosttyResult;
    pub fn ghostty_snapshot_decoder_set(
        decoder: GhosttySnapshotDecoder,
        option: c_int,
        value: *const c_void,
    ) -> GhosttyResult;
    pub fn ghostty_snapshot_decoder_decode(
        decoder: GhosttySnapshotDecoder,
        terminal: *mut GhosttyTerminal,
    ) -> GhosttyResult;
    pub fn ghostty_snapshot_decoder_free(decoder: GhosttySnapshotDecoder);

    pub fn ghostty_terminal_grid_ref(terminal: GhosttyTerminal, point: GhosttyPoint, out_ref: *mut GhosttyGridRef) -> GhosttyResult;
    pub fn ghostty_grid_ref_row(grid_ref: *const GhosttyGridRef, out_row: *mut GhosttyRow) -> GhosttyResult;
    pub fn ghostty_grid_ref_cell(grid_ref: *const GhosttyGridRef, out_cell: *mut GhosttyCell) -> GhosttyResult;
    pub fn ghostty_row_get(row: GhosttyRow, data: c_int, out: *mut c_void) -> GhosttyResult;
    pub fn ghostty_cell_get(cell: GhosttyCell, data: c_int, out: *mut c_void) -> GhosttyResult;

    pub fn ghostty_free(allocator: *const GhosttyAllocator, ptr: *mut u8, len: usize);
}
