/**
 * Size markers: the server writes `ESC ] 7807 ; COLS ; ROWS BEL` into a terminal's output
 * whenever its PTY size changes (ws/routes/terminal.rs, `SIZE_MARKER_PREFIX`). Programs
 * that redraw in place (Claude Code) move the cursor by amounts that are only right at
 * the width they drew for, so a replay of saved output must resize the view at the same
 * points.
 */

export const SIZE_MARKER_OSC = 7807;

const MARKER = /\x1b\]7807;(\d+);(\d+)\x07/g;

/** A stretch of output and the size it was written at (`undefined`: not recorded). */
export type SizedSegment = { size?: { cols: number; rows: number }; data: string };

/** Split saved output at its size markers, which are dropped. */
export function splitAtSizes(output: string): SizedSegment[] {
	const segments: SizedSegment[] = [];
	let current: SizedSegment = { data: '' };
	let last = 0;
	for (const match of output.matchAll(MARKER)) {
		current.data += output.slice(last, match.index);
		last = match.index + match[0].length;
		const cols = Number(match[1]);
		const rows = Number(match[2]);
		if (current.data || current.size) segments.push(current);
		current = { size: cols > 0 && rows > 0 ? { cols, rows } : undefined, data: '' };
	}
	current.data += output.slice(last);
	if (current.data || current.size) segments.push(current);
	return segments;
}
