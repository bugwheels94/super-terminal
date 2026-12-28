/**
 * Keys the terminal view handles itself instead of ghostty-web's key encoder.
 *
 * ghostty-web is Ghostty's terminal core. The Ghostty app adds the platform's
 * conventions on top, and xterm.js (the view before) built them in. Without them, a
 * comparison of both views in Chrome on macOS shows these regressions:
 *
 * - Option types characters on macOS (å, €, and @ [ ] { } | ~ on many layouts). The
 *   encoder only knows that when it is compiled for macOS, never in WebAssembly, so
 *   it treats Option as Alt: Option+a sends `ESC å`.
 * - Cmd shortcuts belong to the app (Cmd+A, Cmd+K, Cmd+R): ghostty-web types the
 *   letter into the shell.
 * - Option+Left/Right: Terminal.app, iTerm2 and xterm.js send ESC b / ESC f, the
 *   shell's word movement. The encoder sends `ESC [1;3D`, which shells don't bind
 *   (zsh drops `ESC [1;3` and types `D`).
 * - Ghostty's legacy encoding adds xterm's modifyOtherKeys / fixterms sequences for
 *   modified Enter, Tab and Escape and Ctrl+Shift+<character> (Shift+Enter is
 *   `ESC [27;2;13~`). Shells don't bind those: zsh swallows Shift+Enter and types part
 *   of Ctrl+Shift+A. Ctrl+[ comes out as `ESC [91;5u` instead of Escape, since the
 *   browser reports `[` where macOS gives the app ESC.
 * - Shift+PageUp/PageDown scrolled the view; the encoder sends them to the program.
 *
 * Programs that ask for more (the kitty keyboard protocol, as Claude Code does) get the
 * encoder's full reporting: `legacy` is false then, and only the macOS Option and Cmd
 * conventions apply.
 */

export type KeyEventLike = Pick<KeyboardEvent, 'key' | 'altKey' | 'ctrlKey' | 'metaKey' | 'shiftKey'> &
	Partial<Pick<KeyboardEvent, 'code'>>;

export type HostKeyAction =
	/** Send this to the program instead. */
	| { send: string }
	/** Scroll the view by this many pages. */
	| { scroll: number }
	/** Neither the view nor the program: the app's (or browser's) shortcut. */
	| 'decline'
	/** ghostty-web encodes it. */
	| undefined;

export type KeyContext = {
	mac: boolean;
	/** No keyboard protocol enabled by the program (kitty flags are 0). */
	legacy: boolean;
};

export function hostKeyAction(event: KeyEventLike, { mac, legacy }: KeyContext): HostKeyAction {
	const { key, altKey: alt, ctrlKey: ctrl, metaKey: cmd, shiftKey: shift } = event;
	const typesText = Array.from(key).length === 1;
	// Alt as a prefix, as xterm sends it (Option+Shift+Enter is ESC CR).
	const altPrefix = alt ? '\x1b' : '';

	if (mac) {
		if (cmd) {
			// Copy, paste and cut stay with the view (and the browser's paste event).
			if (!ctrl && !alt && ['c', 'v', 'x'].includes(key.toLowerCase())) return undefined;
			// Shortcuts: Cmd with characters and arrows (other keys go on as xterm sent them).
			if (typesText || key.startsWith('Arrow')) return 'decline';
		}
		// The character Option typed (with Shift too), as is.
		if (alt && !ctrl && typesText) return { send: key };
		if (alt && !ctrl && !shift && legacy) {
			if (key === 'ArrowLeft') return { send: '\x1bb' }; // backward-word
			if (key === 'ArrowRight') return { send: '\x1bf' }; // forward-word
		}
	}

	if (shift && !ctrl && !alt && !cmd && (key === 'PageUp' || key === 'PageDown')) {
		return { scroll: key === 'PageUp' ? -1 : 1 };
	}

	if (!legacy) return undefined;
	if (key === 'Enter' && (shift || ctrl || cmd)) return { send: altPrefix + '\r' };
	if (key === 'Tab' && (ctrl || alt || cmd)) return { send: shift ? '\x1b[Z' : '\t' };
	if (key === 'Escape' && (shift || ctrl || cmd)) return { send: altPrefix + '\x1b' };
	// Option turns `[` into `“` on macOS, so Ctrl+Option+[ is matched by the physical key.
	if (ctrl && !cmd && (key === '[' || (alt && event.code === 'BracketLeft'))) return { send: altPrefix + '\x1b' };
	// xterm sent nothing; as CSI u it ends up typed into shells.
	if (ctrl && shift && !alt && !cmd && typesText) return 'decline';
	return undefined;
}
