/**
 * Pure helpers for command marks (see commandMarks.ts): which command to jump to, and
 * turning a command's buffer lines into the text to copy.
 */

export type View = {
	/** Top line of the view, in buffer lines. */
	viewportY: number;
	atBottom: boolean;
	/** Where the last jump went, and the view it left (a jump to a command near the
	 * bottom can't scroll it to the top, so the view alone doesn't say where we are). */
	lastJump?: { line: number; viewportY: number };
};

/** Where to step from: the last jump if the view hasn't moved since. */
function from(view: View, otherwise: number) {
	const jump = view.lastJump;
	return jump && jump.viewportY === view.viewportY ? jump.line : otherwise;
}

/**
 * Start line of the command before the view: the closest one above the top line, or
 * the latest one when the view is at the bottom (the current prompt isn't a command).
 */
export function previousStart(starts: number[], view: View): number | undefined {
	const before = from(view, view.atBottom ? Infinity : view.viewportY);
	let found: number | undefined;
	for (const line of starts) if (line < before && (found === undefined || line > found)) found = line;
	return found;
}

/** Start line of the first command below the top line; `undefined` means "go to the bottom". */
export function nextStart(starts: number[], view: View): number | undefined {
	const after = from(view, view.viewportY);
	let found: number | undefined;
	for (const line of starts) if (line > after && (found === undefined || line < found)) found = line;
	return found;
}

export type BufferLine = {
	text: string;
	/** Continues the previous line (wrapped because the terminal was too narrow). */
	wrapped: boolean;
};

/**
 * The text of output lines: wrapped lines joined back, trailing blank lines dropped.
 * `promptSpill`: output that didn't end in a newline left zsh's PROMPT_SP marker (`%`,
 * or `#` for root) at the end of the last line (the server reports it as `eolMark`).
 */
export function outputText(lines: BufferLine[], promptSpill = false): string {
	const joined: string[] = [];
	for (const line of lines) {
		if (line.wrapped && joined.length) joined[joined.length - 1] += line.text;
		else joined.push(line.text);
	}
	const trimmed = joined.map((line) => line.replace(/\s+$/, ''));
	while (trimmed.length && trimmed[trimmed.length - 1] === '') trimmed.pop();
	if (promptSpill && trimmed.length) {
		const last = trimmed.length - 1;
		trimmed[last] = trimmed[last].replace(/[%#]$/, '').replace(/\s+$/, '');
		if (trimmed[last] === '') trimmed.pop();
	}
	return trimmed.join('\n');
}

/** Commands as the server's screen emulator reports them (get:terminal-marks). */
export type ScreenMarks = {
	/** Rows of its screen and scrollback. */
	total: number;
	/** `eolMark`: the output's last line ends with zsh's PROMPT_SP marker (see outputText). */
	commands: { prompt: number; output: number | null; eolMark?: boolean }[];
};

export type MarkedCommand = { prompt: number; output?: number; eolMark?: boolean };

/**
 * The server's command rows as rows of a view's buffer of `bufferLength` lines. Counted
 * from the bottom: both hold the same screen, but their oldest scrollback rows can differ
 * (scrollback is trimmed in whole pages). Commands above the view's oldest row are dropped.
 */
export function toViewRows(marks: ScreenMarks, bufferLength: number): MarkedCommand[] {
	const shift = bufferLength - marks.total;
	return marks.commands
		.map((c) => ({
			prompt: c.prompt + shift,
			output: c.output === null ? undefined : c.output + shift,
			eolMark: !!c.eolMark,
		}))
		.filter((c) => c.prompt >= 0);
}
