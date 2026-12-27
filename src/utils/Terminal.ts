/**
 * Terminal views: ghostty-web, Ghostty's terminal emulator (libghostty-vt) compiled to
 * WebAssembly. The server keeps each terminal's screen in the same library (see
 * crates/super-terminal/src/screen), so views restore its snapshots exactly.
 */
import { FitAddon, SearchAddon, Terminal, init, type ITerminalOptions } from 'ghostty-web';

/**
 * libghostty-vt version of the bundled engine (vendor/ghostty-web). Snapshots restore
 * only on the same version as the server's (crates/ghostty-vt-sys `VERSION`).
 */
export const GHOSTTY_VT_VERSION = '1.1.0';

/** Load the engine; terminals can be created once it resolves. */
export const loadTerminalEngine = () => init();

export type Addons = { fit: FitAddon; search: SearchAddon };

const THEME = {
	black: '#31363b',
	red: '#ed1515',
	green: '#11d116',
	yellow: '#f67400',
	blue: '#1d99f3',
	magenta: '#9b59b6',
	cyan: '#1abc9c',
	white: '#eff0f1',
	brightBlack: '#7f8c8d',
	brightRed: '#c0392b',
	brightGreen: '#1cdc9a',
	brightYellow: '#fdbc4b',
	brightBlue: '#3daee9',
	brightMagenta: '#8e44ad',
	brightCyan: '#16a085',
	brightWhite: '#fcfcfc',
	background: '#31363b',
	foreground: '#eff0f1',
	selectionBackground: '#eff0f1',
	cursor: '#eff0f1',
};

/** A terminal view in `container`. `options.snapshot`: start from a server snapshot. */
export function createTerminal(container: HTMLElement, options: ITerminalOptions) {
	const term = new Terminal({
		fontSize: 13,
		fontFamily: 'Menlo, Consolas, "DejaVu Sans Mono", monospace',
		cursorBlink: true,
		cursorStyle: 'underline',
		...options,
		theme: { ...THEME, ...options.theme },
	});
	const addons: Addons = { fit: new FitAddon(), search: new SearchAddon() };
	term.loadAddon(addons.fit);
	term.loadAddon(addons.search);
	term.open(container);
	term.focus();
	return { xterm: term, addons };
}
