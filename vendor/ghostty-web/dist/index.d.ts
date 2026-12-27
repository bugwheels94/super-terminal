/**
 * A link from a built-in provider. It has no hover callback or decorations,
 * so the same object also satisfies the public xterm.js link shape.
 */
declare type BuiltInLink = Pick<ILink_2, 'text' | 'range' | 'activate'>;

/** Options the built-in providers read on each activation. */
declare type BuiltInLinkOptions = Pick<ITerminalOptions, 'onLinkActivate' | 'linkActivation'>;

export declare class CanvasRenderer {
    private canvas;
    private ctx;
    private fontSize;
    private fontFamily;
    private readonly cellFonts;
    private cursorBlink;
    private theme;
    private liveTheme;
    private themeInputs;
    private heldThemes;
    private source?;
    private devicePixelRatio;
    private readonly followsWindowDevicePixelRatio;
    private cell;
    private palette;
    private cursorBlinkSince?;
    private blinkDeadline;
    private focused;
    private resolvedColors;
    private frameCursor;
    private lastCursor;
    private preedit;
    private preeditRange;
    private lastPreeditKey;
    private lastPreeditRow;
    private frameCursorCell;
    private lastScrollbarState;
    private frame?;
    private inkAscents;
    private glyphPlacements;
    private glyphMetrics?;
    private sprites;
    private readonly downwardSprites;
    private invalidated?;
    /* Excluded from this release type: clearGlyphCache */
    /* Excluded from this release type: invalidateRows */
    private frameSelection;
    private paintedSelection;
    private frameHighlights;
    private paintedHighlights;
    private hoveredHyperlinkId;
    private previousHoveredHyperlinkId;
    private hoveredLinkRange;
    private previousHoveredLinkRange;
    constructor(canvas: HTMLCanvasElement, options?: RendererOptions);
    /**
     * Measure the cell at the device pixel size the glyphs are rasterized at,
     * like Ghostty sizes faces in physical pixels.
     */
    private measureFont;
    /** Cell size in CSS pixels (device pixels over the ratio). */
    private get metrics();
    /* Excluded from this release type: syncDevicePixelRatio */
    /**
     * Remeasure font metrics (call after font loads or changes)
     */
    remeasureFont(): void;
    private lastRgb;
    private lastCss;
    private rgbToCSS;
    /**
     * Resize canvas to fit terminal dimensions
     */
    resize(cols: number, rows: number): void;
    /**
     * Draw one frame of `source`: its held frame or its live native viewport
     * (see RenderSource.getPresentation), with the scrollbar overlay at
     * `scrollbarOpacity` (0 hides it).
     *
     * `presented` is called once per successful pass, after drawing and before
     * the drawn view's dirty state is acknowledged, with that view, also when
     * no rows changed. It must not write, resize or re-enter the renderer; the
     * view's rows are borrowed only for the call. A throw from drawing or from
     * `presented` leaves the view unacknowledged.
     *
     * @returns The inclusive range of viewport rows repainted, or undefined when
     * the frame changed no rows.
     */
    render(source: RenderSource, forceAll?: boolean, scrollbarOpacity?: number, timestamp?: number, presented?: (view: NativeRenderView | HeldFrameView, line: State['line']) => void): {
        start: number;
        end: number;
    } | undefined;
    private paint;
    /**
     * Render a single line using two-pass approach:
     * 1. First pass: Draw all cell backgrounds
     * 2. Second pass: Draw all cell text and decorations
     * (then a third pass redraws tall glyphs of the row below that reach up here)
     *
     * This two-pass approach is necessary for proper rendering of complex scripts
     * like Devanagari where diacritics (like vowel sign ि) can extend LEFT of the
     * base character into the previous cell's visual area. If we draw backgrounds
     * and text in a single pass (cell by cell), the background of cell N would
     * cover any left-extending portions of graphemes from cell N-1.
     *
     * Everything is confined to this row's band, so the band's pixels depend only
     * on this row, the row below it (whose tall glyphs reach up into it) and the
     * sprites of the row above that spill down into it (recorded in
     * downwardSprites when that row was last painted). An incremental frame that
     * repaints the band therefore produces exactly the pixels of a full redraw,
     * provided the band repaints whenever either neighbor's overflow changes, and
     * pixels outside the band are never touched.
     */
    private renderLine;
    private renderLineBand;
    /** Draw a line's text and decorations (pass 2), in CSS pixels. */
    private renderLineText;
    /**
     * Whether a grid cell is covered by the preedit and so not drawn. Upstream
     * skips the cells whose column is in the range
     * (src/renderer/generic.zig:2998-3008 @58deb5f); a wide cell that only
     * overlaps it is skipped too so its glyph never shows under the preedit.
     */
    private underPreedit;
    /**
     * Draw the preedit in the terminal's default foreground, underlined across
     * every cell it covers (`addPreeditCell`, src/renderer/generic.zig:2895-2918,
     * 3628-3671 @58deb5f), into the band being painted: its own row's, or
     * without the underline the band above, which shows its upward overflow.
     * Units past the last column are not drawn. Emoji take the emoji constraint
     * the committed cell would (upstream applies it to every color glyph,
     * SharedGrid.zig renderGlyph) over the cells the committed cell's glyph may
     * use; other text is drawn unconstrained, as upstream's preedit glyphs skip
     * addGlyph's constraints.
     */
    private renderPreedit;
    /**
     * The preedit's row as `constraintWidth` reads it: the frame's cells with
     * the drawn units in place of those they cover, so an emoji unit may grow
     * into a following blank cell exactly as the committed cell would.
     */
    private preeditConstraintRow;
    /**
     * Device-pixel position of a column boundary: a whole multiple of the cell,
     * so adjacent fills meet without a gap or overlap at any DPR.
     */
    private deviceX;
    /** Device-pixel position of a row boundary (see deviceX). */
    private deviceY;
    /** CSS font for a cell's style. */
    private cellFont;
    /** Text drawn for a cell: its full grapheme cluster, or its single codepoint. */
    private cellText;
    /**
     * Whether a cell's glyph may reach above its own row band: its measured ink
     * ascent (cached per font and text) plus a margin for hinting, synthetic bold
     * and anti-aliasing exceeds the baseline offset. This only limits which cells
     * pass 3 redraws; it is evaluated identically in every frame.
     */
    private mayReachRowAbove;
    /** Match the CSS pixels returned by Canvas measureText for individual glyphs. */
    private constraintMetrics;
    /**
     * Place an emoji, symbol or icon using the same neighboring cells in every
     * paint pass. Return null for unconstrained text.
     */
    private constrainedGlyph;
    /**
     * Placement of `text` under `constraint` across `cells` (null when it draws
     * unchanged), cached by font, text and cells: the constraint must be the one
     * `glyphConstraint(text)` selects, so the key determines it.
     */
    private placeConstrained;
    /**
     * Draw a constrained glyph at a cell's CSS-pixel origin. Text is drawn under
     * the plain devicePixelRatio scale set by the caller; scale the glyph about
     * its pen origin, then restore it.
     */
    private fillPlaced;
    /**
     * Render a cell's background only (Pass 1 of two-pass rendering)
     * Selection highlighting is integrated here to avoid z-order issues with
     * complex glyphs (like Devanagari) that extend outside their cell bounds.
     * Draws in device pixels: the caller has set an identity transform and passes
     * the row band's device-pixel edges.
     */
    private renderCellBackground;
    /**
     * Draw a cell and return whether its sprite extends into the next band.
     * Selection foreground color is applied here to match the selection background.
     */
    private renderCellText;
    /** Whether a cell belongs to the hovered OSC 8 hyperlink or regex link range. */
    private isHoveredLink;
    /**
     * Run `draw` once per column of a cell, in device pixels on the shared
     * rounded cell edges, like Ghostty's one-cell decoration sprites.
     */
    private drawDecorations;
    /**
     * Whether a cell is drawn as a built-in sprite instead of font text.
     * Grapheme clusters keep font text.
     */
    private isSpriteCell;
    /**
     * Draw a sprite cell in the current fill style and alpha, on the device-pixel
     * edges its background uses, so neighbouring sprites tile without seams.
     */
    private renderCellSprite;
    /** A sprite cell's cached operations and the device pixel of its top-left. */
    private cellSprite;
    /**
     * The cursor a frame draws in `style`. Ported from libghostty-vt 1.1.0
     * (vt-1.1.0 @ 58deb5fb) `src/renderer/generic.zig`: `rebuildCells` cursor
     * color (2789-2826) and block cursor text color (2854-2884), and `addCursor`
     * (3539-3626): on a wide character, or on its spacer tail, it covers both cells.
     * Only the theme's own cursor/cursorAccent stand for the `cursor-color` and
     * `cursor-text` configuration; its defaults do not.
     */
    private frameCursorFor;
    /**
     * The preedit's colors: the terminal's default foreground and background
     * (upstream `state.colors`, generic.zig:2900-2904 and 1676-1680 @58deb5f),
     * which follow OSC 10/11 and reverse video. A null background leaves the
     * row's theme fill.
     */
    private preeditColors;
    /**
     * Text color under a block cursor for a theme background the terminal could
     * not take. A translucent background is drawn at full opacity. A fully
     * transparent one has no color of its own, so the text is black or white,
     * whichever contrasts more with the cursor `fill` (black if it is unknown).
     * Opaque and invalid backgrounds are returned unchanged.
     */
    private defaultCursorText;
    /** `color` as the canvas resolves it for a fill (see ResolvedColor). */
    private resolveColor;
    /** Text color of the cell at (x, y) under a block cursor, if it is under one. */
    private cursorTextColor;
    /**
     * Fill the cursor sprite in its row band. The caller has set an identity
     * transform; `top`/`bottom` are the band's device-pixel edges, and cell edges
     * are rounded like the backgrounds, so every frame draws the same pixels.
     * The canvas has no padding for a bar centered on the grid's left edge, so
     * such a bar starts at that edge instead.
     */
    private renderCursor;
    /* Excluded from this release type: nextCursorBlink */
    private startCursorBlink;
    private stopCursorBlink;
    /* Excluded from this release type: resetCursorBlink */
    /* Excluded from this release type: setFocus */
    /**
     * Update theme colors. Live frames use the new theme from the next render.
     * A synchronized-output frame keeps the theme it was captured with: the
     * engine colors change together with this call, so a capture taken since
     * the previous call matches the outgoing live theme and is pinned to it
     * here (a capture pinned earlier keeps its older theme).
     */
    setTheme(theme: ITheme): void;
    /**
     * Update font size
     */
    setFontSize(size: number): void;
    /**
     * Update font family
     */
    setFontFamily(family: string): void;
    /* Excluded from this release type: setPreedit */
    /**
     * Enable/disable cursor blinking
     */
    setCursorBlink(enabled: boolean): void;
    /**
     * Get current font metrics
     */
    /**
     * Render scrollbar (Phase 2)
     * Shows scroll position and allows click/drag interaction
     * @param opacity Opacity level (0-1) for fade in/out effect
     */
    private renderScrollbar;
    /**
     * Cell size in CSS pixels, for layout. Pixel sizes sent to the PTY use the
     * device-pixel backing store instead (see FontMetrics).
     */
    getMetrics(): FontMetrics;
    /* Excluded from this release type: getCellMetrics */
    /* Excluded from this release type: getFrameCursorCell */
    /* Excluded from this release type: getDevicePixelRatio */
    /* Excluded from this release type: surfacePoint */
    /**
     * Get canvas element
     */
    getCanvas(): HTMLCanvasElement;
    /** Whether the cell at viewport (x, y) is selected in the current render pass. */
    private isInSelection;
    /**
     * The search match drawn at viewport (x, y) in the current pass. Callers
     * pass a wide character's own column, so its spacer tail is covered too.
     */
    private searchAt;
    private overlayBackground;
    private overlayForeground;
    /* Excluded from this release type: getHoveredHyperlinkId */
    /** Set the currently hovered hyperlink ID for rendering underlines. */
    setHoveredHyperlinkId(hyperlinkId: number): void;
    /**
     * Set the currently hovered link range for rendering underlines (for regex-detected URLs)
     * Pass null to clear the hover state
     */
    setHoveredLinkRange(range: {
        startX: number;
        startY: number;
        endX: number;
        endY: number;
    } | null): void;
    /**
     * Get character cell width (for coordinate conversion)
     */
    get charWidth(): number;
    /**
     * Get character cell height (for coordinate conversion)
     */
    get charHeight(): number;
    /**
     * Clear entire canvas
     */
    clear(): void;
    /**
     * Cleanup resources
     */
    dispose(): void;
}

/** Standalone providers can supply just the base codepoint of each cell. */
declare interface Cell {
    getCodepoint(): number;
    getChars?(): string;
    getWidth?(): number;
}

/**
 * Cell style flags (bitfield)
 */
export declare enum CellFlags {
    BOLD = 1,
    ITALIC = 2,
    UNDERLINE = 4,
    STRIKETHROUGH = 8,
    INVERSE = 16,
    INVISIBLE = 32,
    BLINK = 64,
    FAINT = 128,
    OVERLINE = 256
}

/** The whole cell in device pixels. */
declare interface CellMetrics extends DecorationMetrics {
    width: number;
    height: number;
    /** Distance from the cell top to the baseline. */
    baseline: number;
    /** Unrounded advance, used to centre glyphs in a wider cell. */
    faceWidth: number;
    /** Unrounded line height. */
    faceHeight: number;
    /**
     * Offset of the bottom of the face from the bottom of the cell (unrounded,
     * +Y up): where the face sits after the baseline was rounded.
     */
    faceY: number;
}

/**
 * Cursor position and visibility
 */
export declare interface Cursor {
    x: number;
    y: number;
    visible: boolean;
}

/** Decoration and sprite geometry of a cell, in device pixels. Positions are from the cell top. */
declare interface DecorationMetrics {
    boxThickness: number;
    cursorThickness: number;
    underlinePosition: number;
    underlineThickness: number;
    strikethroughPosition: number;
    strikethroughThickness: number;
    /** May be negative (above the cell). */
    overlinePosition: number;
    overlineThickness: number;
    /** Constraint height for Nerd Font icons (unrounded). */
    iconHeight: number;
    /** Constraint height for icons limited to one cell width (unrounded). */
    iconHeightSingle: number;
}

/**
 * Dirty state from RenderState
 */
export declare enum DirtyState {
    NONE = 0,
    PARTIAL = 1,
    FULL = 2
}

export declare class EventEmitter<T> {
    private listeners;
    get hasListeners(): boolean;
    /* Excluded from this release type: onSubscriptionChange */
    private disposed;
    readonly fire: (arg: T, shouldContinue?: () => boolean) => void;
    event: IEvent<T>;
    dispose(): void;
}

export declare class FitAddon implements ITerminalAddon {
    private _terminal?;
    private _resizeObserver?;
    private _resizeDebounceTimer?;
    private _lastCols?;
    private _lastRows?;
    private _isResizing;
    private _fontMetricsListener?;
    /**
     * Activate the addon (called by Terminal.loadAddon)
     */
    activate(terminal: ITerminalCore): void;
    /**
     * Dispose the addon and clean up resources
     */
    dispose(): void;
    /**
     * Fit the terminal to its container
     *
     * Calculates optimal dimensions and resizes the terminal.
     * Does nothing if dimensions cannot be calculated or haven't changed.
     */
    fit(): void;
    private _handleFontMetricsChange;
    /**
     * Propose dimensions to fit the terminal to its container
     *
     * Calculates cols and rows based on:
     * - Terminal container element dimensions (clientWidth/Height)
     * - Terminal element padding
     * - Font metrics (character cell size)
     * - Scrollbar width reservation
     *
     * @returns Proposed dimensions or undefined if cannot calculate
     */
    proposeDimensions(): ITerminalDimensions | undefined;
    /**
     * Observe the terminal's container for resize events
     *
     * Sets up a ResizeObserver to automatically call fit() when the
     * container size changes. Resize events are debounced to avoid
     * excessive calls during window drag operations.
     *
     * Call dispose() to stop observing.
     */
    observeResize(): void;
}

/**
 * Cell size in CSS pixels. The grid is laid out in whole device pixels, so at
 * a fractional devicePixelRatio (or an odd device size at DPR 2) these values
 * are fractions: device pixels divided by the ratio. Use them for CSS layout.
 * Pixel sizes reported to applications and the PTY are device pixels, the
 * canvas backing store (`getCanvas().width` x `.height`), not these CSS
 * values (see Terminal.onFontMetricsChange).
 */
export declare interface FontMetrics {
    width: number;
    height: number;
    baseline: number;
}

/* Excluded from this release type: getGhostty */

/**
 * Main Ghostty WASM wrapper class
 */
export declare class Ghostty {
    /** Raw instance exports (kept raw: tests read `exports.memory`). */
    private exports;
    private memory;
    private readonly impl;
    /**
     * @param wasmInstance An instantiated libghostty-vt WASM module. Its ABI is
     * validated here; a malformed or mismatched module throws.
     */
    constructor(wasmInstance: WebAssembly.Instance);
    createKeyEncoder(): KeyEncoder;
    createTerminal(cols?: number, rows?: number, config?: GhosttyTerminalConfig): GhosttyTerminal;
    /** Restore an independent terminal from an owned snapshot, keeping its size and modes. */
    restoreTerminal(snapshot: Uint8Array, config?: GhosttyTerminalConfig): GhosttyTerminal;
    /**
     * Load the WASM module from a path or URL. Base64 `data:` URLs are decoded
     * without a fetch, so `connect-src` need not allow `data:`. Without a path,
     * uses the copy embedded in the packaged build, else resolves
     * `ghostty-vt.wasm` next to the package root.
     * Unreadable/uncompilable candidate paths fall through to the next
     * candidate (all reasons are reported if none works); a module that
     * compiles but fails ABI validation throws immediately.
     */
    static load(wasmPath?: string): Promise<Ghostty>;
    private static compileFromPath;
    private static fromModule;
}

/**
 * Public renderer cell DTO. The bridge translates upstream render cells into
 * this stable shape.
 */
export declare interface GhosttyCell {
    codepoint: number;
    fg_r: number;
    fg_g: number;
    fg_b: number;
    bg_r: number;
    bg_g: number;
    bg_b: number;
    flags: number;
    width: number;
    hyperlink_id: number;
    grapheme_len: number;
    /** Whether fg/bg are the default colors (absent: unknown; renderers treat black bg as default). */
    fg_default?: boolean;
    bg_default?: boolean;
    /** No native RGB background: leave the canvas theme (including its alpha) visible. */
    bg_use_theme?: boolean;
    /**
     * SGR 4:x variant: 0 none, 1 single, 2 double, 3 curly, 4 dotted, 5 dashed.
     * When absent, CellFlags.UNDERLINE denotes a single underline.
     */
    underline_style?: UnderlineStyle;
    /** Underline color (SGR 58) as 0xRRGGBB; -1 or absent: the text color. */
    underline_color?: number;
}

/**
 * GhosttyTerminal - one terminal emulator instance.
 *
 * Render reads follow the RenderState model: `update()` refreshes the render
 * snapshot (dirty state persists until `markClean()`), `getViewport()` returns
 * all active-screen cells at once.
 *
 * The native viewport is the one authority for which rows are visible
 * (`getScrollState`, `scrollViewport`); `getRenderView()` reads those rows.
 * `getLine`, `getViewport`, `getCursor`, `getGrapheme*`, `getHyperlinkUri`
 * and `isRowWrapped` keep their active-screen meaning however the viewport is
 * scrolled, and no read moves it.
 */
export declare class GhosttyTerminal {
    private readonly impl;
    private freed;
    private pendingHighSurrogate;
    /** Use-after-free-checked wrapper of the bridge's render view (created on first use). */
    private renderView;
    /** Active render hold seen last (0: none) and when it was first seen (see `getPresentation`). */
    private holdId;
    private holdSince;
    /** Monotonic milliseconds for the hold timeout; replaceable in tests. */
    private clock;
    constructor(exports: RawExports, memory: WebAssembly.Memory, colsOrSnapshot?: number | {
        snapshot: Uint8Array;
        config?: GhosttyTerminalConfig;
    }, rows?: number, config?: GhosttyTerminalConfig);
    get cols(): number;
    get rows(): number;
    /** Capture native state in an independent, version-specific byte array. */
    snapshot(): Uint8Array;
    /* Excluded from this release type: getSnapshotMetadata */
    /** Feed VT data. An empty write is a no-op. */
    write(data: string | Uint8Array): void;
    /** Feed bytes up to and including the first requested native parser boundary. */
    writeUntil(data: Uint8Array, boundaries: readonly VTBoundary[]): VTWriteResult;
    /* Excluded from this release type: getScrollState */
    /* Excluded from this release type: scrollViewport */
    /**
     * xterm.js `Terminal.clear()` on the active screen: the cursor row becomes
     * row 0 with its cells and styles, the other rows are blank in the default
     * style, history is erased, the cursor keeps its column and the viewport
     * follows the active area. A no-op with the cursor on row 0 and no history.
     * Pending wrap is cleared. Right after a write that ended inside a sequence
     * or UTF-8 character, or in origin mode with a top or left margin, only
     * the primary screen's history is erased. See `NativeTerminal.clearViewport`.
     */
    clearViewport(): boolean;
    /* Excluded from this release type: getRenderView */
    resize(cols: number, rows: number): void;
    /** Release the terminal. Idempotent; every other method throws afterwards. */
    free(): void;
    /**
     * The real cell size in pixels (rounded to integers). Size reports (XTWINOPS
     * 14/16/18 t, mode 2048) are declined until it is set, instead of reporting
     * invented pixel values. A change re-applies the size natively, which ends a
     * synchronized-output hold and sends a mode 2048 report if enabled.
     */
    setCellPixelSize(widthPx: number, heightPx: number): void;
    /** The active screen's Kitty keyboard protocol flags. */
    getKittyKeyboardFlags(): number;
    /**
     * The default cursor. Applied immediately while the program hasn't selected a
     * cursor (DECSCUSR); otherwise kept for the next RIS or DECSCUSR 0.
     */
    setDefaultCursorStyle(style: 'block' | 'underline' | 'bar', blink: boolean): void;
    /* Excluded from this release type: setScrollbackLimit */
    /* Excluded from this release type: setColors */
    /* Excluded from this release type: encodeMouseEvent */
    /* Excluded from this release type: resetMouseEncoder */
    /* Excluded from this release type: encodePaste */
    /* Excluded from this release type: measurePreedit */
    /* Excluded from this release type: encodeFocus */
    /* Excluded from this release type: enableHostEvents */
    /* Excluded from this release type: setProgramStatusEnabled */
    /* Excluded from this release type: setClipboardWriteEnabled */
    /* Excluded from this release type: effects */
    /* Excluded from this release type: takeHostEvents */
    /* Excluded from this release type: enableRenderHold */
    /* Excluded from this release type: releaseRenderHold */
    /* Excluded from this release type: isPresentationHeld */
    /* Excluded from this release type: renderHoldDeadline */
    /* Excluded from this release type: getPresentation */
    /** Track the active hold; a new hold id restarts the timeout. Returns the id. */
    private noteRenderHold;
    /* Excluded from this release type: selectionGesture */
    /* Excluded from this release type: resetSelectionGesture */
    /* Excluded from this release type: selectionRevision */
    /* Excluded from this release type: hasSelection */
    /* Excluded from this release type: createSearch */
    /**
     * Select from `start` (the anchor) to `end`, both in the active screen's
     * SCREEN space (`y` = absolute buffer row: history first, then the active
     * area). The terminal tracks the endpoints, so the selection moves with its
     * content through output, history pruning, ED3 and reflow; endpoints whose
     * rows are pruned are remapped to the oldest retained row. Switching between
     * primary and alternate screen, or a full reset, clears it. Throws RangeError
     * for points outside the active screen.
     */
    setSelectionRange(start: ScreenPoint, end: ScreenPoint): void;
    /**
     * The active screen's selection endpoints as they are now (read on every
     * call; never cache them across writes or resizes).
     */
    getSelectionRange(): ScreenSelection | null;
    /**
     * Bounds of the logical (soft-wrapped) line under the active screen's
     * SCREEN point (`x`, `y`), read now: SCREEN points, both inclusive, `start`
     * before `end`. Uses Ghostty's line selection, so a semantic prompt state
     * change (prompt, input, output) bounds the line and leading and trailing
     * blanks (empty cells, NUL, space, tab) are excluded. Does not change the
     * selection. Undefined for a point outside the active screen or a line with
     * no non-blank content.
     */
    getLogicalLine(x: number, y: number): {
        start: ScreenPoint;
        end: ScreenPoint;
    } | undefined;
    /** Remove the active screen's selection. */
    clearSelection(): void;
    /**
     * The selection as copy text, formatted like Ghostty's own copy (plain, soft
     * wraps unwrapped, trailing blanks trimmed, spacers of wide characters
     * omitted, full graphemes). '' when there is no selection.
     */
    getSelectionText(): string;
    /**
     * Update render state from terminal. Safe to call repeatedly; the dirty
     * state (full/partial/none) persists until markClean(), and a primary <->
     * alternate screen switch reports FULL.
     */
    update(): DirtyState;
    /**
     * Active-screen cursor (refreshes the render state first): active-area
     * position and logical visibility, also while the native viewport is
     * scrolled (the render view has the viewport-relative cursor).
     */
    getCursor(): RenderStateCursor;
    /** Default colors from render state */
    getColors(): RenderStateColors;
    /** Check if a specific row is dirty */
    isRowDirty(y: number): boolean;
    /* Excluded from this release type: getRowSelection */
    /* Excluded from this release type: getRowHighlights */
    /** Mark render state as clean (call after rendering) */
    markClean(): void;
    /**
     * All active-screen cells, row-major. Returns a reusable pool: do not retain
     * it across calls.
     */
    getViewport(): GhosttyCell[];
    /** One active-screen row as deep copies (safe to retain), or null if out of range. */
    getLine(y: number): GhosttyCell[] | null;
    /** For compatibility with old API */
    isDirty(): boolean;
    /** Check if a full redraw is needed (screen change, resize, etc.) */
    needsFullRedraw(): boolean;
    /** Mark render state as clean after rendering */
    clearDirty(): void;
    isAlternateScreen(): boolean;
    hasBracketedPaste(): boolean;
    hasFocusEvents(): boolean;
    /* Excluded from this release type: mouseTrackingMode */
    hasMouseTracking(): boolean;
    /** XTSHIFTESCAPE: true to report Shift, false to bypass, undefined for host defaults. */
    getMouseShiftCapture(): boolean | undefined;
    /** Get dimensions - for compatibility */
    getDimensions(): {
        cols: number;
        rows: number;
    };
    /** Get number of scrollback lines (history, not including active screen) */
    getScrollbackLength(): number;
    /**
     * Get a line from the scrollback buffer (fresh objects).
     * @param offset 0 = oldest line, (length-1) = most recent scrollback line
     */
    getScrollbackLine(offset: number): GhosttyCell[] | null;
    /** Whether an active-screen row continues the previous row (soft wrap). */
    isRowWrapped(row: number): boolean;
    /**
     * Whether a scrollback line continues the previous line (soft wrap).
     * @param offset 0 = oldest line, (length-1) = most recent scrollback line
     */
    isScrollbackRowWrapped(offset: number): boolean;
    /**
     * Get the hyperlink URI for a cell at the given position.
     * @param row Row index (0-based, in active viewport)
     * @param col Column index (0-based)
     * @returns The URI string, or null if no hyperlink at that position
     */
    getHyperlinkUri(row: number, col: number): string | null;
    /**
     * Get the hyperlink URI for a cell in the scrollback buffer.
     * @param offset Scrollback line offset (0 = oldest, scrollback_len-1 = newest)
     * @param col Column index (0-based)
     */
    getScrollbackHyperlinkUri(offset: number, col: number): string | null;
    /**
     * Check if there are pending responses from the terminal.
     * Responses are generated by escape sequences like DSR (Device Status Report).
     * Low-level polling only: throws after `enableHostEvents()`.
     */
    hasResponse(): boolean;
    /**
     * Read pending responses (in order, at most 256 bytes per call), or null if
     * none are pending. Loop until null to drain. Low-level polling only:
     * throws after `enableHostEvents()`.
     */
    readResponse(): string | null;
    /**
     * Query arbitrary terminal mode by number (unknown modes report false).
     * @param mode Mode number (e.g., 25 for cursor visibility, 2004 for bracketed paste)
     * @param isAnsi True for ANSI modes, false for DEC modes (default: false)
     */
    getMode(mode: number, isAnsi?: boolean): boolean;
    /**
     * Get all codepoints for a grapheme cluster at the given position.
     * @returns Array of codepoints, or null for invalid coordinates
     */
    getGrapheme(row: number, col: number): number[] | null;
    /** The grapheme cluster at the given position as a string (' ' when empty). */
    getGraphemeString(row: number, col: number): string;
    /**
     * Get all codepoints for a grapheme cluster in the scrollback buffer.
     * @param offset Scrollback line offset (0 = oldest)
     */
    getScrollbackGrapheme(offset: number, col: number): number[] | null;
    /** A scrollback grapheme cluster as a string (' ' when empty). */
    getScrollbackGraphemeString(offset: number, col: number): string;
    private assertLive;
}

/**
 * Terminal configuration.
 * RGB values use 0xRRGGBB. Without colorPresence, 0 means "use the default";
 * explicit presence distinguishes pure black from the default.
 */
declare interface GhosttyTerminalConfig {
    /** Native page-granular physical-line budget; zero disables history. */
    scrollbackLimit?: number;
    fgColor?: number;
    bgColor?: number;
    cursorColor?: number;
    palette?: number[];
    /** Explicit color presence; when absent, a 0 color means the default. */
    colorPresence?: {
        foreground?: boolean;
        background?: boolean;
        cursor?: boolean;
        /** Bit i marks palette[i] as explicitly set, including pure black. */
        palette?: number;
    };
}

/**
 * A frame captured at the start of a render hold, drawn by the renderer in
 * place of the live view (`RenderSource.getPresentation` in lib/renderer.ts).
 * It is fixed: cells, grapheme
 * clusters, colors and cursor are those of the moment the hold began. Live getters, the public buffer and replies are unaffected by it.
 * Dirty tracking is relative to what the renderer painted last, live or held.
 */
export declare interface HeldFrameView {
    getDimensions(): {
        cols: number;
        rows: number;
    };
    /** Captured history length for the scrollbar, never live rows during a hold. */
    getScrollbackLength(): number;
    /** Copies of one captured row, or null if out of range. */
    getLine(y: number): GhosttyCell[] | null;
    getCursor(): RenderStateCursor;
    /** The colors at capture. */
    getColors(): RenderViewColors;
    /** The captured grapheme cluster at (row, col) (' ' when empty). */
    getGraphemeString(row: number, col: number): string;
    /**
     * Search highlights of captured row `y` (empty when none). Captured only
     * when the frame equals the last painted live frame; otherwise the frame
     * has none, never live geometry.
     */
    getRowHighlights(y: number): readonly SearchHighlight[];
    isRowDirty(y: number): boolean;
    needsFullRedraw(): boolean;
    /** Acknowledged by the renderer after painting and presenting this frame. */
    clearDirty(): void;
}

/**
 * A terminal buffer (normal or alternate screen)
 */
export declare interface IBuffer {
    /** Buffer type: 'normal' or 'alternate' */
    readonly type: 'normal' | 'alternate';
    /** Cursor column (0-indexed). Stays on the last column while a wrap is pending. */
    readonly cursorX: number;
    /** Cursor row (0-indexed), relative to baseY. */
    readonly cursorY: number;
    /** Absolute row at the top of the viewport. */
    readonly viewportY: number;
    /** Absolute row where the active grid begins, after retained history. */
    readonly baseY: number;
    /** Number of lines: retained history plus the rows. */
    readonly length: number;
    /**
     * Get a live view of row y. When history is pruned, the view stays at
     * that index. Copy the text to keep the original content.
     * @param y Absolute line index (0 = oldest history line)
     * @returns Line view, or undefined if out of bounds or the buffer is inactive
     */
    getLine(y: number): IBufferLine | undefined;
    /**
     * A new empty cell, for example to reuse with IBufferLine.getCell(x, cell).
     */
    getNullCell(): IBufferCell;
}

/**
 * A single cell in the buffer
 */
export declare interface IBufferCell {
    /** Character(s) in this cell: '' when empty, else the full grapheme cluster */
    getChars(): string;
    /** Unicode codepoint (0 when empty); for a cluster, its last UTF-16 code unit */
    getCode(): number;
    /** Cell width: 2 for a wide character, 0 for its spacer, else 1 */
    getWidth(): number;
    /**
     * xterm.js color mode: 0 (default) or 0x3000000 (RGB). Palette colors are
     * resolved natively, so they report RGB.
     */
    getFgColorMode(): number;
    /** Background color mode, as getFgColorMode() */
    getBgColorMode(): number;
    /** Foreground color as 0xRRGGBB, or -1 for the default color */
    getFgColor(): number;
    /** Background color as 0xRRGGBB, or -1 for the default color */
    getBgColor(): number;
    /** Whether the foreground uses the RGB color mode */
    isFgRGB(): boolean;
    /** Whether the background uses the RGB color mode */
    isBgRGB(): boolean;
    /** Always false: palette colors report RGB */
    isFgPalette(): boolean;
    /** Always false: palette colors report RGB */
    isBgPalette(): boolean;
    /** Whether the foreground is the default color */
    isFgDefault(): boolean;
    /** Whether the background is the default color */
    isBgDefault(): boolean;
    /** Whether the cell has default colors and no style, hyperlink or underline color */
    isAttributeDefault(): boolean;
    /** Whether cell has bold style */
    isBold(): number;
    /** Whether cell has italic style */
    isItalic(): number;
    /** Whether cell has underline style */
    isUnderline(): number;
    /** SGR 4 variant, or UnderlineStyle.NONE when not underlined. */
    getUnderlineStyle(): UnderlineStyle;
    /** Whether the cell has an overline (SGR 53). */
    isOverline(): number;
    /** Whether cell has strikethrough style */
    isStrikethrough(): number;
    /** Whether cell has blink style */
    isBlink(): number;
    /** Whether cell has inverse video style */
    isInverse(): number;
    /** Whether cell has invisible style */
    isInvisible(): number;
    /** Whether cell has faint/dim style */
    isFaint(): number;
    /** Whether cell has faint/dim style (CSI 2 m) */
    isDim(): number;
    /** Get hyperlink ID for this cell (0 = no link) */
    getHyperlinkId(): number;
    /** Get the Unicode codepoint for this cell */
    getCodepoint(): number;
}

/** An xterm.js 5.5.0 buffer position: `x` and `y` are both one-based. */
export declare interface IBufferCellPosition {
    /** Column (1-based). */
    x: number;
    /** Absolute buffer line (1-based, including scrollback). */
    y: number;
}

/**
 * Represents a coordinate in the terminal buffer
 */
declare interface IBufferCellPosition_2 {
    x: number;
    y: number;
}

/**
 * A single line in the buffer
 */
export declare interface IBufferLine {
    /** Length of the line (in columns) */
    readonly length: number;
    /** Whether this line continues the previous line (a soft wrap, as in xterm.js) */
    readonly isWrapped: boolean;
    /**
     * Get a copy of a cell from this line
     * @param x Column index (0-indexed)
     * @param cell A cell from getNullCell() or getCell() to load into and return
     * @returns Cell object or undefined if out of bounds
     */
    getCell(x: number, cell?: IBufferCell): IBufferCell | undefined;
    /**
     * Translate the line to a string. Empty cells become spaces; a wide
     * character's spacer adds nothing unless the range starts on it.
     * @param trimRight Whether to drop trailing empty cells (written spaces stay; default: false)
     * @param startColumn Start column (default: 0)
     * @param endColumn End column, exclusive (default: length); clamped to the line
     * @returns String representation of the line
     */
    translateToString(trimRight?: boolean, startColumn?: number, endColumn?: number): string;
}

/**
 * Top-level buffer API namespace (xterm.js 5.5.0 `IBufferNamespace`).
 * Only the active buffer is readable: the inactive one reads as empty
 * (length 0, no lines, zero coordinates).
 */
export declare interface IBufferNamespace {
    /** The currently active buffer: `normal` or `alternate` itself. */
    readonly active: IBuffer;
    /** The normal buffer (primary screen); the same object on every access. */
    readonly normal: IBuffer;
    /** The alternate buffer (used by full-screen apps like vim); the same object on every access. */
    readonly alternate: IBuffer;
    /**
     * Fires with the new active buffer when the active screen changes after a
     * write, and on every reset. Switches that cancel out within one write do
     * not fire.
     */
    readonly onBufferChange: IEvent<IBuffer>;
}

/**
 * Buffer range for selection coordinates
 */
export declare interface IBufferRange {
    start: {
        x: number;
        y: number;
    };
    end: {
        x: number;
        y: number;
    };
}

/**
 * Represents a range in the terminal buffer
 * Can span multiple lines for wrapped links
 */
declare interface IBufferRange_2 {
    start: IBufferCellPosition_2;
    end: IBufferCellPosition_2;
}

export declare interface IDisposable {
    dispose(): void;
}

export declare type IEvent<T> = (listener: (arg: T) => void) => IDisposable;

/**
 * Keyboard event with key and DOM event
 */
export declare interface IKeyEvent {
    key: string;
    domEvent: KeyboardEvent;
}

/** xterm.js 5.5.0 public `ILink`, with a one-based range. */
export declare interface ILink {
    /** The buffer range of the link (1-based, inclusive). */
    range: XtermBufferRange;
    /** The text of the link. */
    text: string;
    /** Decorations to show while hovered. Both default to true when unset. */
    decorations?: ILinkDecorations;
    /** Called when the link is activated. */
    activate(event: MouseEvent, text: string): void;
    /** Called when the mouse starts hovering the link. */
    hover?(event: MouseEvent, text: string): void;
    /** Called when the mouse stops hovering the link. */
    leave?(event: MouseEvent, text: string): void;
    /** Called to clean up resources. */
    dispose?(): void;
}

/**
 * Represents a detected link in the terminal (zero-based, internal).
 */
declare interface ILink_2 {
    /** The URL or text of the link */
    text: string;
    /** The range of the link in the buffer (may span multiple lines) */
    range: IBufferRange_2;
    /** Decorations to show while hovered. Both default to true when unset. */
    readonly decorations?: ILinkDecorations;
    /** Called on a link click. The provider decides which modifiers are required. */
    activate(event: MouseEvent): void;
    /**
     * Optional: called when mouse enters/leaves the link, with the mouse event
     * that caused the change when there is one.
     */
    hover?(isHovered: boolean, event?: MouseEvent): void;
    /** Optional: called to clean up resources */
    dispose?(): void;
}

/** xterm.js 5.5.0 `ILinkDecorations`. */
export declare interface ILinkDecorations {
    /** Whether the cursor is set to pointer. */
    pointerCursor: boolean;
    /** Whether the underline is visible. */
    underline: boolean;
}

/** xterm.js 5.5.0 public `ILinkProvider`. */
export declare interface ILinkProvider {
    /**
     * Provide the links on a buffer line.
     * @param bufferLineNumber Absolute buffer line (1-based, including scrollback)
     * @param callback Called with the line's links, or undefined if none
     */
    provideLinks(bufferLineNumber: number, callback: (links: ILink[] | undefined) => void): void;
}

/**
 * Provides link detection for a specific type of link (zero-based, internal).
 * Examples: OSC 8 hyperlinks, URL regex detection
 */
declare interface ILinkProvider_2 {
    /**
     * Provide links for a given row
     * @param y Absolute row in buffer (0-based)
     * @param callback Called with detected links (or undefined if none)
     */
    provideLinks(y: number, callback: (links: ILink_2[] | undefined) => void): void;
    /** Optional: called when terminal is disposed */
    dispose?(): void;
}

/** Snapshot of the public xterm.js 5.5 terminal modes. */
export declare interface IModes {
    readonly applicationCursorKeysMode: boolean;
    readonly applicationKeypadMode: boolean;
    readonly bracketedPasteMode: boolean;
    readonly insertMode: boolean;
    readonly mouseTrackingMode: 'none' | 'x10' | 'vt200' | 'drag' | 'any';
    readonly originMode: boolean;
    readonly reverseWraparoundMode: boolean;
    readonly sendFocusMode: boolean;
    readonly wraparoundMode: boolean;
}

/**
 * Load the default WASM runtime. Concurrent calls share one load and a failed
 * load can be retried. Explicit Ghostty.load() instances remain independent.
 */
export declare function init(): Promise<void>;

/** A zero-based provider as LinkDetector consumes it. */
declare type InternalLinkProvider = ILinkProvider_2;

export declare interface ISearchResult {
    /** Zero-based, newest first; -1 when cleared or no match was found. */
    resultIndex: number;
    resultCount: number;
}

export declare interface ITerminalAddon {
    activate(terminal: ITerminalCore): void;
    dispose(): void;
}

export declare interface ITerminalCore {
    cols: number;
    rows: number;
    element?: HTMLElement;
    textarea?: HTMLTextAreaElement;
    /**
     * Fires when the cell size changes: a font remeasurement, or a
     * devicePixelRatio change remeasuring the whole-device-pixel cell, even at
     * an unchanged CSS size. Pixel reports to the PTY follow the device-pixel
     * canvas backing store (see Terminal.onFontMetricsChange).
     */
    onFontMetricsChange?: IEvent<void>;
}

export declare interface ITerminalDimensions {
    cols: number;
    rows: number;
}

/**
 * Minimal terminal interface required by LinkDetector
 * Keeps coupling low and testing easy
 */
declare interface ITerminalForLinkDetector {
    buffer: {
        active: {
            getLine(y: number): {
                length: number;
                getCell(x: number): unknown;
            } | undefined;
        };
    };
}

/** Minimal terminal interface required by OSC8LinkProvider. */
declare interface ITerminalForOSC8Provider {
    readonly buffer: {
        readonly active: {
            readonly length?: number;
            getLine(y: number): {
                length: number;
                getCell(x: number): {
                    getHyperlinkId(): number;
                } | undefined;
            } | undefined;
        };
    };
    readonly wasmTerm?: {
        getHyperlinkUri(row: number, col: number): string | null;
        getScrollbackHyperlinkUri(offset: number, col: number): string | null;
        getScrollbackLength(): number;
    };
    options?: BuiltInLinkOptions;
}

/** Minimal terminal interface required by UrlRegexProvider. */
declare interface ITerminalForUrlProvider extends LineSource {
    options?: BuiltInLinkOptions;
}

export declare interface ITerminalOptions {
    /**
     * Restore native state when opening. Use trusted bytes from snapshot() on
     * the same libghostty-vt version; keep them unchanged until open() returns.
     * Omitted dimensions keep their saved values. Construction only.
     */
    snapshot?: Uint8Array;
    cols?: number;
    rows?: number;
    /**
     * Blink the cursor while the terminal is focused (530 ms shown, 530 ms
     * hidden). Output restarts the visible phase at most once per 500 ms, so
     * the cursor can still blink briefly between writes. The unfocused cursor
     * never blinks. A program's DECSCUSR overrides the configured blink setting.
     * Default: false.
     */
    cursorBlink?: boolean;
    /**
     * Cursor shape while the terminal is focused. A program's DECSCUSR overrides
     * it. Unfocused, the cursor is a steady hollow block whatever the shape.
     * Default: 'block'.
     */
    cursorStyle?: 'block' | 'underline' | 'bar';
    theme?: ITheme;
    /**
     * Native scrollback budget in physical lines (default 10000).
     * Positive values are approximate: Ghostty allocates/prunes whole pages, so
     * retained history varies with page capacity, width and content. Zero disables
     * history. Infinity removes the limit. Changes apply immediately and may
     * discard history, including when the alternate screen is active.
     */
    scrollback?: number;
    fontSize?: number;
    fontFamily?: string;
    allowTransparency?: boolean;
    convertEol?: boolean;
    /** Follow the prompt when receiving user input. Defaults to true. */
    scrollOnUserInput?: boolean;
    disableStdin?: boolean;
    /** Opt in to ConPTY key records when DEC mode 9001 is set. Kitty takes precedence. Default: false. */
    win32InputMode?: boolean;
    /**
     * How links from the built-in providers (OSC8LinkProvider and
     * UrlRegexProvider, including instances passed to registerLinkProvider())
     * activate. 'modifier' (the default) needs Ctrl/Cmd+click. 'click' also
     * accepts a plain click that starts and ends on the same cell without
     * selecting text; Ctrl/Cmd+click still works, and Shift/Alt clicks stay with
     * selection. The first click of a double or triple click on a link opens it
     * before the later clicks select the word or line; drag or Shift+click to
     * select link text without opening it. The protocol restrictions and
     * onLinkActivate apply either way, and apps with mouse tracking keep their
     * clicks. Copied links retain gesture checks if they keep the original
     * activate function. Providers that replace it handle their own gestures.
     * Read on each click, so it can be changed at runtime.
     */
    linkActivation?: 'modifier' | 'click';
    /**
     * Opens links that the built-in providers (plain text URLs and OSC 8
     * hyperlinks) activate under linkActivation, instead of the default
     * window.open(url, '_blank', 'noopener,noreferrer'). Called only for URLs the
     * default would open: OSC 8 URIs must pass the built-in protocol allowlist and
     * arrive normalised. Links from registerLinkProvider() keep their own
     * activate(). Read on each activation, so it can be changed at runtime.
     */
    onLinkActivate?: (url: string, event: MouseEvent) => void;
    /**
     * Copy a mouse selection to the system clipboard when the button is
     * released. Set false to leave the clipboard alone; onSelectionChange still
     * fires, and copySelection(), the copy shortcut and onClipboardWrite (OSC 52)
     * are unaffected. Can be changed at runtime. Default: true.
     */
    copyOnSelect?: boolean;
    /**
     * Send Ctrl+V for image-only paste when the application shares the browser's
     * system clipboard. Off by default. Does not transfer images to a remote PTY.
     */
    sendCtrlVOnImagePaste?: boolean;
    /**
     * Focus the terminal when open() runs. Set false to leave focus where it is;
     * focus() and pointer input still focus the terminal. Default: true.
     */
    autoFocus?: boolean;
    /** Expose the presented viewport as read-only text for assistive technology.
     * Off by default. Use Terminal.focusAccessibility() to navigate and copy. */
    screenReaderMode?: boolean;
    /** @deprecated Logical scrolling now follows Ghostty immediately. Retained for source compatibility; no easing is applied. */
    smoothScrollDuration?: number;
    ghostty?: Ghostty;
}

export declare interface ITheme {
    foreground?: string;
    background?: string;
    /**
     * Cursor color. A program's OSC 12 overrides it. Unset, the cursor takes the
     * terminal's foreground color.
     */
    cursor?: string;
    /**
     * Color of the text under a block cursor. Unset, the terminal's background
     * color at full opacity, or black or white, whichever contrasts more with the
     * cursor, when the background is fully transparent.
     */
    cursorAccent?: string;
    selectionBackground?: string;
    selectionForeground?: string;
    black?: string;
    red?: string;
    green?: string;
    yellow?: string;
    blue?: string;
    magenta?: string;
    cyan?: string;
    white?: string;
    brightBlack?: string;
    brightRed?: string;
    brightGreen?: string;
    brightYellow?: string;
    brightBlue?: string;
    brightMagenta?: string;
    brightCyan?: string;
    brightWhite?: string;
}

/**
 * Unicode version provider (xterm.js compatibility)
 */
export declare interface IUnicodeVersionProvider {
    readonly activeVersion: string;
}

/**
 * Physical key codes matching Ghostty's internal Key enum.
 * These values are used by Ghostty's key encoder to produce correct escape sequences.
 * Reference: ghostty/src/input/key.zig
 */
export declare enum Key {
    UNIDENTIFIED = 0,
    GRAVE = 1,// ` and ~
    BACKSLASH = 2,// \ and |
    BRACKET_LEFT = 3,// [ and {
    BRACKET_RIGHT = 4,// ] and }
    COMMA = 5,// , and <
    ZERO = 6,
    ONE = 7,
    TWO = 8,
    THREE = 9,
    FOUR = 10,
    FIVE = 11,
    SIX = 12,
    SEVEN = 13,
    EIGHT = 14,
    NINE = 15,
    EQUAL = 16,// = and +
    INTL_BACKSLASH = 17,
    INTL_RO = 18,
    INTL_YEN = 19,
    A = 20,
    B = 21,
    C = 22,
    D = 23,
    E = 24,
    F = 25,
    G = 26,
    H = 27,
    I = 28,
    J = 29,
    K = 30,
    L = 31,
    M = 32,
    N = 33,
    O = 34,
    P = 35,
    Q = 36,
    R = 37,
    S = 38,
    T = 39,
    U = 40,
    V = 41,
    W = 42,
    X = 43,
    Y = 44,
    Z = 45,
    MINUS = 46,// - and _
    PERIOD = 47,// . and >
    QUOTE = 48,// ' and "
    SEMICOLON = 49,// ; and :
    SLASH = 50,// / and ?
    ALT_LEFT = 51,
    ALT_RIGHT = 52,
    BACKSPACE = 53,
    CAPS_LOCK = 54,
    CONTEXT_MENU = 55,
    CONTROL_LEFT = 56,
    CONTROL_RIGHT = 57,
    ENTER = 58,
    META_LEFT = 59,
    META_RIGHT = 60,
    SHIFT_LEFT = 61,
    SHIFT_RIGHT = 62,
    SPACE = 63,
    TAB = 64,
    CONVERT = 65,
    KANA_MODE = 66,
    NON_CONVERT = 67,
    DELETE = 68,
    END = 69,
    HELP = 70,
    HOME = 71,
    INSERT = 72,
    PAGE_DOWN = 73,
    PAGE_UP = 74,
    DOWN = 75,
    LEFT = 76,
    RIGHT = 77,
    UP = 78,
    NUM_LOCK = 79,
    KP_0 = 80,
    KP_1 = 81,
    KP_2 = 82,
    KP_3 = 83,
    KP_4 = 84,
    KP_5 = 85,
    KP_6 = 86,
    KP_7 = 87,
    KP_8 = 88,
    KP_9 = 89,
    KP_PLUS = 90,// Keypad +
    KP_BACKSPACE = 91,
    KP_CLEAR = 92,
    KP_CLEAR_ENTRY = 93,
    KP_COMMA = 94,
    KP_PERIOD = 95,// Keypad .
    KP_DIVIDE = 96,// Keypad /
    KP_ENTER = 97,// Keypad Enter
    KP_EQUAL = 98,
    KP_MEMORY_ADD = 99,
    KP_MEMORY_CLEAR = 100,
    KP_MEMORY_RECALL = 101,
    KP_MEMORY_STORE = 102,
    KP_MEMORY_SUBTRACT = 103,
    KP_MULTIPLY = 104,// Keypad *
    KP_PAREN_LEFT = 105,
    KP_PAREN_RIGHT = 106,
    KP_MINUS = 107,// Keypad -
    KP_SEPARATOR = 108,
    NUMPAD_UP = 109,
    NUMPAD_DOWN = 110,
    NUMPAD_RIGHT = 111,
    NUMPAD_LEFT = 112,
    NUMPAD_BEGIN = 113,
    NUMPAD_HOME = 114,
    NUMPAD_END = 115,
    NUMPAD_INSERT = 116,
    NUMPAD_DELETE = 117,
    NUMPAD_PAGE_UP = 118,
    NUMPAD_PAGE_DOWN = 119,
    ESCAPE = 120,
    F1 = 121,
    F2 = 122,
    F3 = 123,
    F4 = 124,
    F5 = 125,
    F6 = 126,
    F7 = 127,
    F8 = 128,
    F9 = 129,
    F10 = 130,
    F11 = 131,
    F12 = 132,
    F13 = 133,
    F14 = 134,
    F15 = 135,
    F16 = 136,
    F17 = 137,
    F18 = 138,
    F19 = 139,
    F20 = 140,
    F21 = 141,
    F22 = 142,
    F23 = 143,
    F24 = 144,
    F25 = 145,
    FN_LOCK = 146,
    PRINT_SCREEN = 147,
    SCROLL_LOCK = 148,
    PAUSE = 149,
    BROWSER_BACK = 150,
    BROWSER_FAVORITES = 151,
    BROWSER_FORWARD = 152,
    BROWSER_HOME = 153,
    BROWSER_REFRESH = 154,
    BROWSER_SEARCH = 155,
    BROWSER_STOP = 156,
    EJECT = 157,
    LAUNCH_APP_1 = 158,
    LAUNCH_APP_2 = 159,
    LAUNCH_MAIL = 160,
    MEDIA_PLAY_PAUSE = 161,
    MEDIA_SELECT = 162,
    MEDIA_STOP = 163,
    MEDIA_TRACK_NEXT = 164,
    MEDIA_TRACK_PREVIOUS = 165,
    POWER = 166,
    SLEEP = 167,
    AUDIO_VOLUME_DOWN = 168,
    AUDIO_VOLUME_MUTE = 169,
    AUDIO_VOLUME_UP = 170,
    WAKE_UP = 171,
    COPY = 172,
    CUT = 173,
    PASTE = 174
}

/**
 * Key action
 */
export declare enum KeyAction {
    RELEASE = 0,
    PRESS = 1,
    REPEAT = 2
}

/**
 * Key Encoder - converts keyboard events into terminal escape sequences
 */
export declare class KeyEncoder {
    private readonly impl;
    private disposed;
    constructor(exports: RawExports);
    setOption(option: KeyEncoderOption, value: boolean | number): void;
    setKittyFlags(flags: KittyKeyFlags): void;
    encode(event: KeyEvent): Uint8Array;
    /**
     * Copy the terminal's key-encoding state (cursor-key and keypad modes,
     * alt-escape prefix, modifyOtherKeys, Kitty flags) into this encoder. Also
     * resets macOS option-as-alt and WIN32_INPUT to false, even in mode 9001.
     * Set WIN32_INPUT after syncing if needed. The terminal must come from the
     * same `Ghostty` instance.
     */
    syncFromTerminal(terminal: GhosttyTerminal): void;
    dispose(): void;
    private assertLive;
}

/**
 * Key encoder options
 */
export declare enum KeyEncoderOption {
    CURSOR_KEY_APPLICATION = 0,// DEC mode 1
    KEYPAD_KEY_APPLICATION = 1,// DEC mode 66
    IGNORE_KEYPAD_WITH_NUMLOCK = 2,// DEC mode 1035
    ALT_ESC_PREFIX = 3,// DEC mode 1036
    MODIFY_OTHER_KEYS_STATE_2 = 4,// xterm modifyOtherKeys
    KITTY_KEYBOARD_FLAGS = 5,// Kitty protocol flags
    WIN32_INPUT = 6
}

/**
 * Key event structure
 */
export declare interface KeyEvent {
    action: KeyAction;
    key: Key;
    mods: Mods;
    consumedMods?: Mods;
    composing?: boolean;
    utf8?: string;
    unshiftedCodepoint?: number;
    /** Optional Windows message data for WIN32_INPUT. VT infers omitted fields. */
    win32?: {
        /** WM_KEYDOWN/UP virtual key (0..255; zero means infer). */
        virtualKey?: number;
        /** Low byte of the scan code (0..255; zero means infer). */
        scanCode?: number;
        /** Extended-key bit, used only with a nonzero scan code. */
        extended?: boolean;
        /** WM_CHAR UTF-16 code unit; explicit zero means no character. */
        unicodeChar?: number;
    };
}

/**
 * TypeScript type definitions for libghostty-vt WASM API
 * Based on include/ghostty/vt/*.h from Ghostty repository
 */
/**
 * Kitty keyboard protocol flags
 * From include/ghostty/vt/key/encoder.h
 */
declare enum KittyKeyFlags {
    DISABLED = 0,
    DISAMBIGUATE = 1,// Disambiguate escape codes
    REPORT_EVENTS = 2,// Report press and release
    REPORT_ALTERNATES = 4,// Report alternate key codes
    REPORT_ALL = 8,// Report all events
    REPORT_ASSOCIATED = 16,// Report associated text
    ALL = 31
}

/** The buffer subset needed to map string matches back to screen cells. */
declare interface LineSource {
    buffer: {
        active: {
            getLine(y: number): Row | undefined;
        };
    };
    wasmTerm?: {
        getLogicalLine(x: number, y: number): IBufferRange_2 | undefined;
    };
}

/**
 * Manages link detection across multiple providers with intelligent caching.
 *
 * The detector owns every link a provider returns: it calls the link's
 * dispose() once when the cache evicts it, when a reply arrives too late or is
 * superseded, when its provider is unregistered and when the detector is
 * disposed. A link passed to retainLink() is disposed only once it is released.
 */
export declare class LinkDetector {
    private terminal;
    private registrations;
    private generation;
    /* Excluded from this release type: revision */
    private linkCache;
    private readonly sources;
    /** Match a refreshed hover without treating another provider's tooltip as the same link. */
    sameHover(a: ILink_2, b: ILink_2): boolean;
    private rowScans;
    private readonly owners;
    private readonly retained;
    private retains;
    private readonly released;
    constructor(terminal: ITerminalForLinkDetector);
    /**
     * Register a zero-based link provider after those already registered.
     * Disposing the result unregisters it, drops its pending replies and
     * disposes its links; it does not call the provider's own dispose().
     */
    registerProvider(provider: InternalLinkProvider): IDisposable;
    /**
     * Keep `link` from being disposed while the caller still uses it, typically
     * the hovered link from its hover until after its leave callback. Disposing
     * the result releases it: the link is disposed then if the cache evicted it
     * meanwhile and nothing else retains it. LinkDetector.dispose() disposes
     * retained links too, and the results then do nothing.
     */
    retainLink(link: ILink_2): IDisposable;
    /**
     * Get link at the specified buffer position
     * @param col Column (0-based)
     * @param row Absolute row in buffer (0-based)
     * @returns Link at position, or undefined if none or if the row changed while scanning
     */
    getLinkAt(col: number, row: number): Promise<ILink_2 | undefined>;
    /** The earliest provider's cached link at a position, from providers up to `last`. */
    private cachedLinkAt;
    /**
     * Ask every registered provider about a row, once per row until it is invalidated.
     */
    private scanRow;
    /**
     * Cache a link for fast lookup
     *
     * Cache by position: a URI may occur in multiple distinct OSC 8 links,
     * and the public native API does not expose their exact identity.
     */
    private cacheLink;
    /** Remove a cache entry. Returns its link for release(). */
    private evict;
    /**
     * Dispose links that the cache does not hold and the caller does not hold.
     * Call only after the detector's state is consistent: a link's dispose() may
     * reenter the detector. Errors are collected, or rethrown asynchronously.
     */
    private release;
    /** Empty the cache and forget every scan. Returns the evicted links for release(). */
    private clear;
    /**
     * Check if a position is within a link's range
     */
    private isPositionInLink;
    /**
     * Invalidate cache when terminal content changes
     * Should be called on terminal write, resize, or clear
     */
    invalidateCache(): void;
    /**
     * Invalidate cache for specific rows
     * Used when only part of the terminal changed
     */
    invalidateRows(startRow: number, endRow: number): void;
    /**
     * Dispose and cleanup
     */
    dispose(): void;
}

/**
 * Modifier keys
 */
export declare enum Mods {
    NONE = 0,
    SHIFT = 1,
    CTRL = 2,
    ALT = 4,
    SUPER = 8,// Windows/Command key
    CAPSLOCK = 16,
    NUMLOCK = 32
}

/**
 * One terminal-to-host effect, in the order the native parser produced it.
 * `reply` chunks are the same ≤256-byte, UTF-8-safe strings `readResponse()`
 * returns; other events split them at their position.
 */
declare type NativeHostEvent = TerminalReport | {
    readonly type: 'reply';
    readonly data: string;
}
/** One BEL (0x07) executed by the parser; never an OSC/DCS terminator. */
| {
    readonly type: 'bell';
}
/** OSC 0/2 set the title (also an unchanged or empty one); copied when it happened. */
| {
    readonly type: 'title';
    readonly title: string;
}
/** Decoded text an application wrote to the standard clipboard (OSC 52 and equivalents). */
| {
    readonly type: 'clipboard-write';
    readonly text: string;
};

/**
 * One host pointer event for the native mouse encoder. The encoder decides
 * from the terminal's current modes whether and how the event is reported
 * (tracking mode, format, motion dedup, out-of-view drops).
 */
declare interface NativeMouseEvent {
    action: 'press' | 'release' | 'motion';
    /** `null` = motion without a pressed button. `four`..`seven` are wheel buttons. */
    button: 'left' | 'middle' | 'right' | 'four' | 'five' | 'six' | 'seven' | 'eight' | 'nine' | null;
    /**
     * Device pixels (CSS pixels from the canvas origin times the devicePixelRatio,
     * like Ghostty's physical pixels); negative or beyond the grid is allowed.
     */
    x: number;
    y: number;
    /** Whole device-pixel cell size; the grid is `cols * cellWidth` x `rows * cellHeight`, unpadded. */
    cellWidth: number;
    cellHeight: number;
    mods: Mods;
    /**
     * Whether a physical button is held after this DOM event (true for a press,
     * false for the release of the last button). Wheel events are not held buttons.
     */
    anyButtonPressed: boolean;
}

/**
 * Live renderer view of the visible native viewport: the rows of upstream's
 * RenderState (src/terminal/render.zig:511-609 @246f7028)
 * for wherever the active screen's viewport currently is, as the renderer
 * draws it (`RenderSource.getRenderView` in lib/renderer.ts). One stable object per
 * terminal; every read reflects the terminal now (refreshed lazily), and
 * `getScrollState()` describes the same rows. Holds are not applied here:
 * select a held frame with the facade's `getPresentation()` first.
 */
export declare interface NativeRenderView {
    getDimensions(): {
        cols: number;
        rows: number;
    };
    /** Same as the terminal's `getScrollState()`: the position of the rows below. */
    getScrollState(): NativeScrollState;
    /** Live history length (rows above the active area). */
    getScrollbackLength(): number;
    /** Copies of one visible row (viewport y), or null if out of range. */
    getLine(y: number): GhosttyCell[] | null;
    /**
     * Viewport-relative cursor. `x/y` (= `viewportX/Y`) are viewport
     * coordinates. When the cursor's row is not visible, `visible` is false,
     * `viewportX/Y` are -1 and `x/y` keep the active-area position (never drawn).
     */
    getCursor(): RenderStateCursor;
    /** Default and cursor colors the rows below resolve against. */
    getColors(): RenderViewColors;
    /** Full grapheme cluster of a visible cell (' ' when empty). */
    getGraphemeString(row: number, col: number): string;
    /** Hyperlink URI of a visible cell, or null. */
    getHyperlinkUri(row: number, col: number): string | null;
    isRowDirty(y: number): boolean;
    needsFullRedraw(): boolean;
    /** Acknowledged by the renderer after painting and presenting this view (marks the render state clean). */
    clearDirty(): void;
}

/**
 * A native viewport command, upstream `Terminal.ScrollViewport`
 * (src/terminal/Terminal.zig:2809-2854 @246f7028):
 * `top` = oldest retained row, `bottom` = follow the active area, `delta` =
 * rows down (negative is up), `prompt` = signed OSC 133 prompt count,
 * `row` = absolute first visible row (the
 * `NativeScrollState.offset` space). Native `PageList.scroll` clamps and
 * decides whether the result follows the active area.
 */
declare type NativeScrollCommand = {
    kind: 'top' | 'bottom';
} | {
    kind: 'delta';
    rows: number;
} | {
    kind: 'prompt';
    count: number;
} | {
    kind: 'row';
    row: number;
};

/**
 * The active screen's native viewport position: upstream
 * `PageList.Scrollbar` (src/terminal/PageList.zig:3811-3879 @246f7028, read
 * through GHOSTTY_TERMINAL_DATA_SCROLLBAR) plus which screen it belongs to and
 * whether the viewport follows the active area (`PageList.viewport == .active`,
 * GHOSTTY_TERMINAL_DATA_VIEWPORT_ACTIVE). Rows count from the oldest retained
 * row: `offset` is the first visible row, `total - len` the first active row.
 * Upstream has no change notification; poll once per frame or write batch and
 * diff (include/ghostty/vt/terminal.h:2489-2505).
 */
declare type NativeScrollState = Scrollbar & {
    screen: 'primary' | 'alternate';
    following: boolean;
};

/**
 * One find session over one terminal. No handles or untracked grid refs
 * escape. Finding never touches the terminal's selection: the session's
 * matches are a render overlay (`getRowHighlights`), like Ghostty's search
 * thread feeding the renderer (Surface.zig searchCallback). The session that
 * found last is the one displayed.
 */
declare interface NativeSearch {
    /**
     * Catch up with the terminal, step to the next (older) or previous match,
     * scrolling it into view if needed. `null` when there is no match; an empty
     * needle ends the search. Throws once disposed or the terminal is freed.
     */
    find(needle: string, direction: 'next' | 'previous'): {
        resultIndex: number;
        resultCount: number;
    } | null;
    /** Free the session and remove its highlights. Idempotent, also after the terminal is freed. */
    dispose(): void;
}

/** Unclamped surface position; Ghostty uses subcell pixels and off-grid drags. */
declare type NativeSelectionEvent = Pick<NativeMouseEvent, 'x' | 'y' | 'cellWidth' | 'cellHeight'> & {
    type: 'PRESS' | 'DRAG' | 'RELEASE' | 'AUTOSCROLL_TICK';
    timeMs: number;
};

/** Detect explicit OSC 8 hyperlinks on the active screen. */
export declare class OSC8LinkProvider implements ILinkProvider_2 {
    private readonly terminal;
    constructor(terminal: ITerminalForOSC8Provider);
    /** Provide the OSC 8 ranges on this absolute buffer row. */
    provideLinks(y: number, callback: (links: BuiltInLink[] | undefined) => void): void;
    dispose(): void;
}

declare class Preedit {
    /** The text of the composition, as reported by the input method. */
    readonly text: string;
    readonly cells: readonly PreeditCell[];
    constructor(
    /** The text of the composition, as reported by the input method. */
    text: string, cells: readonly PreeditCell[]);
    /** Build the preedit for measured clusters, or null when nothing has a cell. */
    static fromClusters(text: string, clusters: readonly PreeditCluster[]): Preedit | null;
    /** The width in cells of all units. */
    width(): number;
    /**
     * Place the preedit at column `start` of a row whose last column is `max`.
     * Leading units are dropped once the text is wider than the space from
     * `start`, and the result shifts left to end at `max`. This keeps upstream's
     * exact arithmetic: the unit that first overflows is still drawn and the
     * shift makes room for it, so text wider than the whole row can still end
     * past `max` (the renderer clips it to the row).
     */
    range(start: number, max: number): PreeditRange;
}

/** One drawn unit of preedit text (upstream `Preedit.Codepoint`). */
declare interface PreeditCell {
    readonly text: string;
    readonly wide: boolean;
}

/** One cell-start unit of measured text. */
declare interface PreeditCluster {
    /** Slice of the measured string; slices concatenate back to it. */
    text: string;
    /** Terminal cells the cluster occupies. */
    width: 0 | 1 | 2;
}

/** Inclusive columns of a placed preedit and the first cell drawn. */
declare interface PreeditRange {
    readonly start: number;
    readonly end: number;
    readonly cellOffset: number;
}

/** OSC 7501. Text is plain, untrusted application output. An empty id is the root. */
export declare interface ProgramStatus {
    state: 'idle' | 'working' | 'done' | 'blocked' | 'error' | 'clear';
    kind: 'none' | 'permission' | 'question' | 'auth';
    /** 0–100 or null when indeterminate. */
    progress: number | null;
    id: string;
    app: string;
    title: string;
    message: string;
}

/** OSC 9;4. A missing percentage is distinct from zero. */
export declare interface ProgressReport {
    state: 'remove' | 'set' | 'error' | 'indeterminate' | 'pause';
    progress: number | null;
}

/** Raw instance exports, as handed to the public constructors. */
declare type RawExports = WebAssembly.Exports & {
    memory: WebAssembly.Memory;
};

/**
 * Choose the view this frame draws: the frame captured when a render hold
 * began, or the live native viewport. A held frame is shown only at the bottom
 * of the viewport with no selection, so it is never mixed with history rows
 * or a live selection overlay; those show the live screen during the hold.
 */
declare function readState(source: RenderSource): {
    source: RenderSource;
    view: NativeRenderView | HeldFrameView;
    held: HeldFrameView | undefined;
    viewportY: number;
    scrollbackLength: number;
    cursor: RenderStateCursor;
    dims: {
        cols: number;
        rows: number;
    };
    hasSelection: boolean;
    line(y: number): GhosttyCell[] | null;
    grapheme(y: number, x: number): string;
};

export declare interface RendererOptions {
    fontSize?: number;
    fontFamily?: string;
    cursorBlink?: boolean;
    theme?: ITheme;
    devicePixelRatio?: number;
}

/**
 * What the renderer draws from: a native terminal (GhosttyTerminal). Each
 * frame draws exactly one view, the live native viewport or the frame a
 * render hold captured, and acknowledges only that view's dirty state.
 */
export declare interface RenderSource {
    /** The live native viewport and its scroll state. */
    getRenderView(): NativeRenderView;
    /**
     * This source, or during a render hold (synchronized output, mode 2026)
     * the frame captured when the hold began. Read on every frame, since it
     * also releases a timed-out hold. A held frame is drawn only at the bottom
     * of the viewport with no selection; otherwise the live view is drawn while
     * the hold continues.
     */
    getPresentation(): this | HeldFrameView;
    /** Whether the terminal has a selection now. Without it nothing is drawn selected. */
    hasSelection(): boolean;
    /**
     * Selected columns (inclusive) of viewport row `y` of the live view, read
     * from the native render state; undefined for a row without selected cells.
     * Read only while `hasSelection()` is true, never for a held frame.
     */
    getRowSelection(y: number): SelectedColumns | undefined;
    /** Live search highlights of viewport row `y`, current match first. */
    getRowHighlights(y: number): readonly SearchHighlight[];
}

/**
 * Default colors from RenderState (`cursor` is null when unset).
 */
declare interface RenderStateColors {
    background: RGB;
    foreground: RGB;
    cursor: RGB | null;
}

/**
 * Cursor state from RenderState: position, viewport position, visibility
 * (DECTCEM) and the DECSCUSR style/blink.
 */
declare interface RenderStateCursor {
    x: number;
    y: number;
    viewportX: number;
    viewportY: number;
    visible: boolean;
    blinking: boolean;
    style: 'block' | 'underline' | 'bar';
    /**
     * The cursor is on the spacer tail of a wide character (RenderState
     * `cursor.viewport.wide_tail`). Reported by render views only; when absent,
     * the renderer derives it from the row.
     */
    wideTail?: boolean;
}

/**
 * RenderState colors of a render view or held frame. `background` is null
 * while the native default background is unset (the canvas theme shows);
 * `cursor` is null when neither the configuration nor OSC 12 set one.
 */
export declare interface RenderViewColors {
    readonly foreground: RGB;
    readonly background: RGB | null;
    readonly cursor: RGB | null;
}

/**
 * RGB color
 */
export declare interface RGB {
    r: number;
    g: number;
    b: number;
}

declare interface Row {
    length: number;
    isWrapped?: boolean;
    getCell(x: number): Cell | undefined;
}

/**
 * A cell in the active screen's SCREEN space: `x` is the column, `y` counts
 * rows from the oldest retained history row (history rows first, then the
 * active area). This is the same row space as ghostty-web's absolute buffer
 * rows on the active screen.
 */
declare interface ScreenPoint {
    x: number;
    y: number;
}

/** Terminal-owned selection endpoints; `start` is the anchor and may follow `end`. */
declare interface ScreenSelection {
    start: ScreenPoint;
    end: ScreenPoint;
}

/**
 * Geometry of PageList.scrollbar() (vt-1.1.0, src/terminal/PageList.zig).
 * Only PageList owns the active/top/pin state. In particular neither edge
 * of the scrollbar tells us whether the viewport follows output.
 */
declare interface Scrollbar {
    total: number;
    offset: number;
    len: number;
}

/**
 * Literal UTF-8 search of Ghostty's active screen and its scrollback. ASCII
 * letters match case-insensitively. Each step synchronously catches up with
 * terminal changes, wraps at the ends and scrolls the current match into
 * view. Matches are highlighted, the current one distinctly; the selection
 * and the clipboard are never touched.
 */
export declare class SearchAddon implements ITerminalAddon {
    private terminal?;
    /** The session of one open surface; a new host (another open) starts a new one. */
    private session?;
    private readonly results;
    private generation;
    /** A snapshot after each find or clear, not a subscription to terminal writes. */
    readonly onDidChangeResults: IEvent<ISearchResult>;
    activate(terminal: Terminal): void;
    /** Start with the newest match and move toward older content. */
    findNext(needle: string): boolean;
    /** Start with the oldest match and move toward newer content. */
    findPrevious(needle: string): boolean;
    /** End the search and remove its highlights. */
    clear(): void;
    dispose(): void;
    private release;
    private find;
}

/**
 * Inclusive columns of one search match on one viewport row. `selected` marks
 * the current match; it is listed first and wins over other matches, as in
 * Ghostty's renderer (generic.zig rebuildRow). A highlight is never the
 * terminal's selection, which paints over both.
 */
export declare interface SearchHighlight {
    readonly start: number;
    readonly end: number;
    readonly selected: boolean;
}

/** Inclusive selected column range of one viewport row. */
declare type SelectedColumns = {
    start: number;
    end: number;
};

declare type State = ReturnType<typeof readState>;

declare type SurfaceConfig = Required<Omit<ITerminalOptions, 'ghostty' | 'snapshot' | 'onLinkActivate'>> & Pick<ITerminalOptions, 'onLinkActivate'>;

/** A position on the canvas in device pixels from its top-left corner. */
declare interface SurfacePoint {
    x: number;
    y: number;
}

/** Public terminal API backed by one embedded browser surface. */
export declare class Terminal implements ITerminalCore {
    private readonly mount;
    private readonly addons;
    private readonly writes;
    private writeIndex;
    private writeTimer?;
    readonly unicode: IUnicodeVersionProvider;
    private readonly publicOptions;
    get options(): SurfaceConfig;
    set options(options: Partial<SurfaceConfig>);
    private readonly events;
    constructor(options?: ITerminalOptions);
    get cols(): number;
    get rows(): number;
    get element(): HTMLElement | undefined;
    get textarea(): HTMLTextAreaElement | undefined;
    get modes(): IModes;
    get buffer(): IBufferNamespace;
    get wasmTerm(): GhosttyTerminal | undefined;
    get renderer(): CanvasRenderer | undefined;
    get onData(): IEvent<string>;
    /**
     * Non-UTF-8 native mouse input, using xterm's binary-string convention.
     * Each character is one byte (0..255): use Uint8Array.from(data, c => c.charCodeAt(0))
     * for WebSocket input, or Buffer.from(data, 'latin1') for a Node PTY. Never UTF-8
     * encode this channel. Ordinary input remains onData; without a subscriber,
     * unsafe raw reports continue to be withheld for string-only consumers.
     */
    get onBinary(): IEvent<string>;
    get onResize(): IEvent<    {
    cols: number;
    rows: number;
    }>;
    get onBell(): IEvent<void>;
    /** Successful selection copies only, not OSC 52 requests or copy attempts. */
    get onCopy(): IEvent<void>;
    /** A pointer selection was committed, not cancelled or set programmatically. */
    get onSelectionCommit(): IEvent<void>;
    /** Successful paint of a viewport with visible text, including held frames. */
    get onContentPainted(): IEvent<void>;
    get onSelectionChange(): IEvent<void>;
    get onKey(): IEvent<IKeyEvent>;
    get onTitleChange(): IEvent<string>;
    /** OSC 7501 reports. Ghostty answers capability queries only while subscribed. */
    get onProgramStatus(): IEvent<ProgramStatus>;
    /** OSC 9;4 progress from the running application. */
    get onProgress(): IEvent<ProgressReport>;
    /**
     * Decoded text the running application asked to place on the system
     * clipboard with OSC 52 (`c`, an empty or a numbered selection; upstream
     * Ghostty delivers iTerm2 OSC 1337 Copy and Kitty OSC 5522 text writes the
     * same way). The text is untrusted output. Ghostty-web never touches the
     * clipboard itself and accepts these writes only while subscribed.
     * Clipboard queries, clears, the primary and selection clipboards, invalid
     * base64 and invalid UTF-8 are ignored.
     */
    get onClipboardWrite(): IEvent<string>;
    /** CSI 8;rows;cols t requests are advisory. Only the host decides whether to resize. */
    get onResizeRequest(): IEvent<WindowResizeRequest>;
    get onScroll(): IEvent<number>;
    /**
     * Fires after the canvas repaints rows, with the inclusive range of viewport
     * rows repainted. Frames that repaint no rows do not fire it: idle wakeups,
     * and a synchronized-output (mode 2026) frame already on screen while the
     * application holds it. Paints in one task are coalesced into one event,
     * delivered in a microtask of that task: after the terminal finishes the
     * write, frame or resize that painted, and before the browser presents it.
     */
    get onRender(): IEvent<    {
    start: number;
    end: number;
    }>;
    get onCursorMove(): IEvent<void>;
    /**
     * The cell size changed because `remeasureFont()` found new font metrics, or
     * because a devicePixelRatio change (zoom, another display) remeasured the
     * whole-device-pixel cell, also when its CSS size stayed the same (1x to 2x).
     * `cols` and `rows` are unchanged; hosts that size the grid to a container
     * refit here. FitAddon does this itself while its last fit is current.
     *
     * Pixel sizes reported to applications (XTWINOPS 14/16 t, in-band resize
     * mode 2048, SGR-pixel mouse) are device pixels: the canvas backing store
     * (`renderer.getCanvas().width` x `.height`), not its CSS size, which
     * differs at any devicePixelRatio other than 1. A host that sets the PTY's
     * pixel size (TIOCSWINSZ `ws_xpixel`/`ws_ypixel`) should send the backing
     * store size after `open()`, each resize or font option change, and this
     * event, so the two agree.
     */
    get onFontMetricsChange(): IEvent<void>;
    /** Compatibility offset from bottom; native position is owned by PageList. */
    get viewportY(): number;
    set viewportY(value: number);
    open(parent: HTMLElement): void;
    /**
     * Capture the complete native VT state (including history and unfinished
     * input) as owned bytes. The upstream format is version-specific.
     * Restore seeds title notifications from the saved title. An empty title
     * after reset is indistinguishable from an explicitly set empty title.
     */
    snapshot(): Uint8Array;
    /**
     * Measure the font again and repaint every row, keeping `cols` and `rows`.
     * The terminal calls this when `document.fonts` finishes loading faces; call
     * it when a font becomes usable without that event (for example a FontFace
     * that was loaded before being added to `document.fonts`). When the cell size
     * changes, the canvas and the reported cell pixel size follow and
     * `onFontMetricsChange` fires. Does nothing before `open()` or after `dispose()`.
     */
    remeasureFont(): void;
    /** Parsed batches complete independently of whether a frame is visible. */
    get onWriteParsed(): IEvent<void>;
    write(data: string | Uint8Array, callback?: () => void): void;
    private parse;
    private drainWrites;
    /**
     * Stop parsing at a native VT boundary. Resume with data.subarray(result.consumed).
     * Requesting `ground` while already there consumes zero bytes.
     * If a synchronous listener fails after parsing, VTWriteError.result holds
     * the committed stop and VTWriteError.cause holds the listener error.
     */
    writeUntil(data: Uint8Array, boundaries: readonly VTBoundary[]): VTWriteResult;
    /**
     * Write data with newline
     */
    writeln(data: string | Uint8Array, callback?: () => void): void;
    paste(data: string): void;
    /** Send to the PTY. Programmatic input leaves viewport and selection alone. */
    input(data: string, wasUserInput?: boolean): void;
    resize(cols: number, rows: number): void;
    clear(): void;
    reset(): void;
    /** Focus the read-only viewport when screenReaderMode is enabled. Escape returns to input. */
    focusAccessibility(): void;
    focus(): void;
    /** Invalidate the Canvas backend's glyph caches and schedule a full repaint. */
    clearTextureAtlas(): void;
    /** Repaint visible rows, both endpoints inclusive. */
    refresh(start: number, end: number): void;
    /** Schedule a full repaint after a canvas failure without writing to the PTY. */
    requestRedraw(): void;
    blur(): void;
    loadAddon(addon: ITerminalAddon): void;
    /* Excluded from this release type: searchHost */
    /**
     * Get the selected text as a string
     */
    getSelection(): string;
    /**
     * Check if there's an active selection
     */
    hasSelection(): boolean;
    /**
     * Clear the current selection
     */
    clearSelection(): void;
    /**
     * Copy the current selection to clipboard
     * @returns true if there was text to copy, false otherwise
     */
    copySelection(): boolean;
    /** Select the entire grid, including history and blank cells. */
    selectAll(): void;
    /** Zero-based absolute buffer rows, including scrollback. Native pins are inclusive. */
    select(column: number, row: number, length: number): void;
    /** Select whole buffer lines, including both endpoint rows. */
    selectLines(start: number, end: number): void;
    /**
     * Get the current viewport Y position.
     *
     * This is the number of lines scrolled back from the bottom of the
     * scrollback buffer. Logical positions are whole rows.
     */
    getViewportY(): number;
    getSelectionPosition(): IBufferRange | undefined;
    /** Return false to leave the event to the host, true to continue processing. */
    attachCustomKeyEventHandler(customKeyEventHandler: (event: KeyboardEvent) => boolean): void;
    /** Return false to bypass terminal wheel handling. */
    attachCustomWheelEventHandler(handler?: (event: WheelEvent) => boolean): void;
    registerLinkProvider(provider: ILinkProvider): IDisposable;
    /**
     * Scroll viewport by a number of lines
     * @param amount Number of lines to scroll (positive = down, negative = up)
     */
    scrollLines(amount: number): void;
    scrollPages(amount: number): void;
    /** Navigate OSC 133 shell prompts relative to the top of the viewport. */
    scrollPrompts(count: number): void;
    scrollToTop(): void;
    scrollToBottom(): void;
    /**
     * Scroll viewport to a specific line in the buffer
     * @param line Line number (0 = top of scrollback, scrollbackLength = bottom)
     */
    scrollToLine(line: number): void;
    getScrollbackLine(offset: number): GhosttyCell[] | null;
    getScrollbackLength(): number;
    getScrollbackGraphemeString(offset: number, col: number): string;
    /**
     * Query terminal mode state
     *
     * @param mode Mode number (e.g., 2004 for bracketed paste)
     * @param isAnsi True for ANSI modes, false for DEC modes (default: false)
     * @returns true if mode is enabled
     */
    getMode(mode: number, isAnsi?: boolean): boolean;
    /**
     * Check if bracketed paste mode is enabled
     */
    hasBracketedPaste(): boolean;
    /**
     * Check if focus event reporting is enabled
     */
    hasFocusEvents(): boolean;
    /**
     * Check if mouse tracking is enabled
     */
    hasMouseTracking(): boolean;
    dispose(): void;
}

/**
 * Opaque terminal pointer (WASM memory address)
 */
export declare type TerminalHandle = number;

declare type TerminalReport = {
    type: 'program-status';
    data: ProgramStatus;
} | {
    type: 'progress';
    data: ProgressReport;
} | {
    type: 'resize-request';
    data: WindowResizeRequest;
};

/**
 * Underline variants, numbered like upstream GhosttySgrUnderline.
 */
export declare enum UnderlineStyle {
    NONE = 0,
    SINGLE = 1,
    DOUBLE = 2,
    CURLY = 3,
    DOTTED = 4,
    DASHED = 5
}

/** Detects plain text URLs across soft wraps, but not across shell prompt boundaries. */
export declare class UrlRegexProvider implements ILinkProvider_2 {
    private terminal;
    /**
     * A bracketed IPv6 host may only directly follow the scheme. Word characters
     * are Unicode-aware, like `\w` in Ghostty's native matcher (src/config/url.zig).
     * This supports internationalized URLs but also includes adjacent prose when
     * there is no separator. Use OSC 8 to specify an exact destination.
     */
    private static readonly URL_REGEX;
    /** A closing `]` can only end an IPv6 host, so keep it. */
    private static readonly TRAILING_PUNCTUATION;
    /** Text a URL may continue through: every URL_REGEX continuation character. */
    private static readonly URL_RUN;
    constructor(terminal: ITerminalForUrlProvider);
    /** Provide all regex-detected URLs that touch the given row. */
    provideLinks(y: number, callback: (links: BuiltInLink[] | undefined) => void): void;
    dispose(): void;
}

/** Parser stops accepted by writeUntil(). A stop may reach multiple boundaries. */
export declare type VTBoundary = 'ground' | 'apc-start' | 'apc-end' | 'dcs-start' | 'dcs-end' | 'osc-start' | 'osc-end';

/**
 * One effect of a terminal's output, in the order the parser produced it.
 * Replies are the owned copy of one WRITE_PTY call's borrowed bytes, never
 * merged, split or decoded here. `reset` is the native RESET callback (RIS),
 * which follows the progress and program-status clears a full reset reports.
 * `focus-report` is appended by Termio after a write that enabled mode 1004.
 */
declare type VTEffect = Exclude<NativeHostEvent, {
    type: 'reply';
}> | {
    readonly type: 'reply';
    readonly bytes: Uint8Array;
} | {
    readonly type: 'reset';
} | {
    readonly type: 'focus-report';
};

/**
 * The single ordered effect stream of one terminal. Native callbacks append
 * (VT owns staging and copying); one consumer drains from the head (Termio
 * owns delivery). Draining is O(1) per effect with amortized compaction, so a
 * consumer that interleaves partial drains with writes never copies the backlog.
 */
declare class VTEffectStream {
    private items;
    private head;
    get size(): number;
    push(effect: VTEffect): void;
    peek(): VTEffect | undefined;
    /** The pending effect `index` places after the head. */
    at(index: number): VTEffect | undefined;
    /** Remove the head, replacing it with `rest` if given (a partially consumed reply). */
    shift(rest?: VTEffect): VTEffect | undefined;
    clear(): void;
}

/**
 * A callback or presentation failed after writeUntil committed parser progress.
 * Resume with input.subarray(error.result.consumed), not the original input.
 */
export declare class VTWriteError extends Error {
    readonly result: VTWriteResult;
    readonly cause: unknown;
    constructor(result: VTWriteResult, cause: unknown);
}

export declare interface VTWriteResult {
    /** Input bytes consumed, including the stopping byte. Can be zero at ground. */
    consumed: number;
    /** Empty if the input ended before a requested stop. */
    reached: VTBoundary[];
    /** If a byte ends one string and opens another, this identifies the one that ended. */
    kind?: 'apc' | 'dcs' | 'osc';
    introducer?: 'esc' | 'c1';
    end?: 'st_esc' | 'st_c1' | 'cancelled' | 'aborted' | 'bel';
    byte?: number;
}

/** CSI 8;rows;cols t. A zero dimension means keep its current value. */
export declare interface WindowResizeRequest {
    rows: number;
    cols: number;
}

/** An xterm.js 5.5.0 buffer range. Both ends are inclusive. */
declare interface XtermBufferRange {
    start: IBufferCellPosition;
    end: IBufferCellPosition;
}

export { }
