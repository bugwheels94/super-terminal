/**
 * Command marks: the shell integration (pty/shell_integration.rs on the server) prints
 * OSC 133 sequences where each prompt starts (A), where a command's output starts (C)
 * and where it ends (D;exit code). The terminal emulators (ghostty-web here,
 * libghostty-vt on the server) record them on the screen's rows, which keeps them
 * through scrolling, reflow and restored snapshots. ghostty-web doesn't expose them, so
 * the server's emulator reports where each command is (get:terminal-marks) when one is
 * needed.
 */
import type { Terminal } from 'ghostty-web';
import { BufferLine, MarkedCommand, ScreenMarks, View, nextStart, outputText, previousStart, toViewRows } from './commandText';

export type CommandMarks = {
	/** Find the commands now; false when the shell marks none. Call before the others. */
	refresh(): Promise<boolean>;
	/** Scroll to the previous / next command; false when there's none. */
	previous(): boolean;
	next(): boolean;
	/**
	 * Output of the command shown at buffer line `line` (or the latest command), or
	 * `undefined` if no command was marked there.
	 */
	outputAt(line?: number): { text: string; lines: number } | undefined;
	dispose(): void;
};

export function trackCommands(
	term: Terminal,
	container: HTMLElement,
	fetchMarks: () => Promise<ScreenMarks | null | undefined>,
): CommandMarks {
	let commands: MarkedCommand[] = [];
	let lastJump: View['lastJump'];
	let flashTimer: ReturnType<typeof setTimeout> | undefined;
	const highlight = document.createElement('div');
	highlight.className = 'command-flash';
	container.appendChild(highlight);

	const buffer = () => term.buffer.active;
	const cursorLine = () => buffer().baseY + buffer().cursorY;
	/** Commands that printed something (an empty Enter press marks a prompt too). */
	const ran = () => commands.filter((c) => c.output !== undefined);

	const view = (): View => ({
		viewportY: buffer().viewportY,
		atBottom: buffer().viewportY >= buffer().baseY,
		lastJump,
	});

	/** Highlight a buffer line briefly. */
	const flash = (line: number) => {
		const row = line - buffer().viewportY;
		if (row < 0 || row >= term.rows) return;
		const height = container.clientHeight / term.rows;
		highlight.style.top = `${row * height}px`;
		highlight.style.height = `${height}px`;
		highlight.classList.add('visible');
		clearTimeout(flashTimer);
		flashTimer = setTimeout(() => highlight.classList.remove('visible'), 700);
	};

	const jump = (line: number) => {
		term.scrollToLine(line);
		// Near the bottom the view can't put the prompt at the top; remember where we are.
		lastJump = { line, viewportY: buffer().viewportY };
		flash(line);
	};

	/** `endCol`: the output ends mid-line there. */
	const lineText = (y: number): BufferLine | undefined => {
		const line = buffer().getLine(y);
		if (!line) return undefined;
		// Keep spaces at the end of a line that continues on the next one.
		const continues = !!buffer().getLine(y + 1)?.isWrapped;
		return { text: line.translateToString(!continues), wrapped: line.isWrapped };
	};

	const output = (command: MarkedCommand) => {
		const start = command.output!;
		const next = commands.find((c) => c.prompt > command.prompt);
		// Up to the next prompt, or everything so far for one still running.
		const end = next ? next.prompt : cursorLine() + 1;
		const lines: BufferLine[] = [];
		for (let y = start; y < end; y++) {
			const line = lineText(y);
			if (line) lines.push(line);
		}
		return { text: outputText(lines), lines: Math.max(0, end - start) };
	};

	return {
		async refresh() {
			lastJump = lastJump && lastJump.viewportY === buffer().viewportY ? lastJump : undefined;
			// Full-screen programs draw on the alternate screen; marks there mean nothing.
			if (buffer().type !== 'normal') return false;
			const marks = await fetchMarks().catch(() => undefined);
			commands = marks ? toViewRows(marks, buffer().length) : [];
			return commands.length > 0;
		},
		previous() {
			const line = previousStart(ran().map((c) => c.prompt), view());
			if (line === undefined) return false;
			jump(line);
			return true;
		},
		next() {
			const line = nextStart(ran().map((c) => c.prompt), view());
			if (line === undefined) {
				term.scrollToBottom();
				lastJump = undefined;
				return false;
			}
			jump(line);
			return true;
		},
		outputAt(line) {
			const done = ran();
			const command =
				line === undefined ? done[done.length - 1] : done.filter((c) => c.prompt <= line).pop();
			return command && output(command);
		},
		dispose() {
			clearTimeout(flashTimer);
			highlight.remove();
			commands = [];
		},
	};
}
