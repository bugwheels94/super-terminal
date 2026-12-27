/**
 * Terminal views: ghostty-web, Ghostty's terminal emulator (libghostty-vt) compiled to
 * WebAssembly. The server keeps each terminal's screen in the same library (see
 * crates/super-terminal/src/screen), so views restore its snapshots exactly.
 */
import { FitAddon, SearchAddon, Terminal, init, type ITerminalOptions } from 'ghostty-web';
import { hostKeyAction } from './keys';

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

const IS_MAC = typeof navigator !== 'undefined' && /Mac|iPhone|iPad|iPod/.test(navigator.platform);

/**
 * Handle keys before the view does: `handler` first (false: the view ignores the key),
 * then the keys the view handles itself (see keys.ts). A view has one handler, so set
 * it through this.
 */
export function setKeyHandler(term: Terminal, handler?: (event: KeyboardEvent) => boolean) {
	term.attachCustomKeyEventHandler((event) => {
		if (handler?.(event) === false) return false;
		const legacy = (term.wasmTerm?.getKittyKeyboardFlags() ?? 0) === 0;
		const action = hostKeyAction(event, { mac: IS_MAC, legacy });
		if (action === undefined) return true;
		// Left to the app or browser: not prevented.
		if (action === 'decline') return false;
		if (event.type === 'keydown') {
			event.preventDefault();
			if ('send' in action) term.input(action.send, true);
			else term.scrollPages(action.scroll);
		}
		return false;
	});
}

/** A terminal view in `container`. `options.snapshot`: start from a server snapshot. */
export function createTerminal(container: HTMLElement, options: ITerminalOptions) {
	const term = new Terminal({
		fontSize: 13,
		fontFamily: 'Menlo, Consolas, "DejaVu Sans Mono", monospace',
		cursorBlink: true,
		cursorStyle: 'underline',
		// ghostty-web copies every selection by default; copy with Cmd/Ctrl+C instead.
		copyOnSelect: false,
		...options,
		theme: { ...THEME, ...options.theme },
	});
	const addons: Addons = { fit: new FitAddon(), search: new SearchAddon() };
	term.loadAddon(addons.fit);
	term.loadAddon(addons.search);
	term.open(container);
	setKeyHandler(term);
	term.focus();
	return { term, addons };
}
