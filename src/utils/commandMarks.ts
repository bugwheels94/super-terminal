/**
 * Command marks: the shell integration (pty/shell_integration.rs on the server) prints
 * OSC 133 sequences where each prompt starts (A), where a command's output starts (C)
 * and where it ends (D;exit code). They're recorded as xterm markers, which stay on
 * their line as the buffer scrolls and go away when the line leaves the scrollback.
 * Saved logs contain the sequences too, so restored terminals get their marks back.
 */
import type { IDisposable, IMarker, Terminal } from 'xterm';
import { BufferLine, View, nextStart, outputText, previousStart } from './commandText';

type Command = {
	prompt: IMarker;
	output?: IMarker;
	end?: IMarker;
	/** Cursor column at the end mark: the output's last line is unfinished when > 0. */
	endX: number;
	/** zsh got to a fresh line by wrapping past its `%` marker (PROMPT_SP). Seen when
	 * the end mark arrives: drawing the prompt clears the line's wrapped flag. */
	spill: boolean;
	exitCode?: number;
};

export type CommandMarks = IDisposable & {
	/** Scroll to the previous / next command; false when there's none. */
	previous(): boolean;
	next(): boolean;
	/**
	 * Output of the command shown at buffer line `line` (or the latest command), or
	 * `undefined` if no command was marked there.
	 */
	outputAt(line?: number): { text: string; lines: number } | undefined;
	/** Whether this terminal's shell marks commands at all. */
	active(): boolean;
};

const alive = (m?: IMarker): m is IMarker => !!m && !m.isDisposed && m.line >= 0;

export function trackCommands(xterm: Terminal): CommandMarks {
	let commands: Command[] = [];
	/** Some shells (macOS's bash 3.2) mark prompts and ends but not output starts. */
	let sawOutputMark = false;
	let lastJump: View['lastJump'];

	const buffer = () => xterm.buffer.active;
	const cursorLine = () => buffer().baseY + buffer().cursorY;
	const live = () => (commands = commands.filter((c) => alive(c.prompt)));
	const current = () => commands[commands.length - 1];
	/** Prompts where a command ran (not empty Enter presses; without output marks, a
	 * command that printed nothing can't be told apart from one, so both are skipped). */
	const ran = () =>
		live().filter((c) => {
			if (sawOutputMark) return alive(c.output);
			if (!alive(c.end)) return false;
			const { start, end } = range(c);
			return end > start;
		});

	const onMark = (data: string) => {
		// Full-screen programs draw on the alternate screen; marks there mean nothing.
		if (buffer().type !== 'normal') return true;
		const [kind, arg] = data.split(';');
		const last = current();
		switch (kind) {
			case 'A': {
				// fish 4 marks prompts itself as well: one command per line.
				if (last && alive(last.prompt) && last.prompt.line === cursorLine()) break;
				const prompt = xterm.registerMarker(0);
				if (prompt) commands.push({ prompt, endX: 0, spill: false });
				break;
			}
			case 'C':
				if (last && !last.output && !last.end) {
					last.output = xterm.registerMarker(0);
					sawOutputMark = true;
				}
				break;
			case 'D':
				// An end without a start is an empty line (bash marks every prompt).
				if (last && !last.end && (last.output || !sawOutputMark)) {
					last.end = xterm.registerMarker(0);
					last.endX = buffer().cursorX;
					last.spill = last.endX === 0 && !!buffer().getLine(cursorLine())?.isWrapped;
					const code = Number(arg);
					last.exitCode = Number.isFinite(code) ? code : undefined;
				}
				break;
		}
		return true;
	};
	const handler = xterm.parser.registerOscHandler(133, onMark);

	const view = (): View => ({
		viewportY: buffer().viewportY,
		atBottom: buffer().viewportY >= buffer().baseY,
		lastJump,
	});

	const flash = (marker: IMarker) => {
		try {
			const decoration = xterm.registerDecoration({
				marker,
				width: xterm.cols,
				backgroundColor: '#5b6b7a',
				layer: 'bottom',
			});
			if (decoration) setTimeout(() => decoration.dispose(), 700);
		} catch {
			// Decorations are an extra; the jump already happened.
		}
	};

	const jump = (command: Command) => {
		xterm.scrollToLine(command.prompt.line);
		// Near the bottom the view can't put the prompt at the top; remember where we are.
		lastJump = { line: command.prompt.line, viewportY: buffer().viewportY };
		flash(command.prompt);
	};

	/** `endCol`: the output ends mid-line there (bash prints the prompt right after it). */
	const lineText = (y: number, endCol?: number): BufferLine | undefined => {
		const line = buffer().getLine(y);
		if (!line) return undefined;
		// Keep spaces at the end of a line that continues on the next one.
		const continues = endCol === undefined && !!buffer().getLine(y + 1)?.isWrapped;
		return { text: line.translateToString(!continues, 0, endCol), wrapped: line.isWrapped };
	};

	/** Buffer lines [start, end) of a command's output. */
	function range(command: Command, next?: Command) {
		let start: number;
		if (alive(command.output)) start = command.output.line;
		else {
			// No output mark: output starts after the prompt (and the command it wraps onto).
			start = command.prompt.line + 1;
			while (buffer().getLine(start)?.isWrapped) start++;
		}
		let end: number;
		let promptSpill = false;
		if (alive(command.end)) {
			end = command.end.line + (command.endX > 0 ? 1 : 0);
			promptSpill = command.spill;
		} else if (next && alive(next.prompt)) end = next.prompt.line;
		else end = cursorLine() + 1; // still running: everything so far
		const endCol = alive(command.end) && command.endX > 0 ? command.endX : undefined;
		return { start, end, endCol, promptSpill };
	}

	const output = (command: Command, next?: Command) => {
		const { start, end, endCol, promptSpill } = range(command, next);
		const lines: BufferLine[] = [];
		for (let y = start; y < end; y++) {
			const line = lineText(y, y === end - 1 ? endCol : undefined);
			if (line) lines.push(line);
		}
		return { text: outputText(lines, promptSpill), lines: end - start };
	};

	return {
		previous() {
			const commands = ran();
			const line = previousStart(commands.map((c) => c.prompt.line), view());
			const target = commands.find((c) => c.prompt.line === line);
			if (!target) return false;
			jump(target);
			return true;
		},
		next() {
			const commands = ran();
			const line = nextStart(commands.map((c) => c.prompt.line), view());
			const target = commands.find((c) => c.prompt.line === line);
			if (!target) {
				xterm.scrollToBottom();
				lastJump = undefined;
				return false;
			}
			jump(target);
			return true;
		},
		outputAt(line) {
			const commands = ran();
			const index =
				line === undefined
					? commands.length - 1
					: commands.reduce((found, c, i) => (c.prompt.line <= line ? i : found), -1);
			if (index < 0) return undefined;
			const all = live();
			const command = commands[index];
			return output(command, all[all.indexOf(command) + 1]);
		},
		active() {
			return live().length > 0;
		},
		dispose() {
			handler.dispose();
			commands.forEach((c) => [c.prompt, c.output, c.end].forEach((m) => m?.dispose()));
			commands = [];
		},
	};
}
