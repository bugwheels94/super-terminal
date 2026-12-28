/**
 * In-page replacement for `window.confirm`. The desktop app's webview (WKWebView via
 * wry) doesn't implement JavaScript dialogs: `confirm()` returns false without showing
 * anything and `alert()` does nothing, so actions behind them silently never ran.
 * Plain DOM, like notify.ts, so it works from any callback.
 */
type ConfirmOptions = {
	/** Label of the confirming button (default "OK"). */
	confirmLabel?: string;
	/** Style the confirming button as destructive. */
	danger?: boolean;
};

/** Ask the user; resolves true if they confirmed, false if they cancelled. */
export function confirmDialog(message: string, { confirmLabel = 'OK', danger = false }: ConfirmOptions = {}) {
	return new Promise<boolean>((resolve) => {
		const previousFocus = document.activeElement as HTMLElement | null;
		const backdrop = document.createElement('div');
		Object.assign(backdrop.style, {
			position: 'fixed',
			inset: '0',
			background: 'rgba(0,0,0,.45)',
			zIndex: '30000',
			display: 'flex',
			alignItems: 'center',
			justifyContent: 'center',
		});

		const box = document.createElement('div');
		box.setAttribute('role', 'alertdialog');
		box.setAttribute('aria-modal', 'true');
		Object.assign(box.style, {
			background: '#2b2b2b',
			color: '#fff',
			borderRadius: '8px',
			padding: '18px 20px 14px',
			minWidth: '320px',
			maxWidth: '480px',
			font: '13px system-ui, sans-serif',
			boxShadow: '0 10px 30px rgba(0,0,0,.4)',
		});

		const text = document.createElement('div');
		text.textContent = message;
		Object.assign(text.style, { whiteSpace: 'pre-wrap', lineHeight: '1.45', marginBottom: '16px' });

		const buttons = document.createElement('div');
		Object.assign(buttons.style, { display: 'flex', justifyContent: 'flex-end', gap: '8px' });
		const button = (label: string, primary: boolean) => {
			const b = document.createElement('button');
			b.type = 'button';
			b.textContent = label;
			Object.assign(b.style, {
				padding: '5px 14px',
				borderRadius: '5px',
				border: '1px solid ' + (primary ? 'transparent' : 'rgba(255,255,255,.3)'),
				background: primary ? (danger ? '#d9443c' : '#2f81f7') : 'transparent',
				color: '#fff',
				font: 'inherit',
				cursor: 'pointer',
			});
			return b;
		};
		const cancel = button('Cancel', false);
		const ok = button(confirmLabel, true);
		buttons.append(cancel, ok);
		box.append(text, buttons);
		backdrop.append(box);

		const close = (result: boolean) => {
			document.removeEventListener('keydown', onKey, true);
			backdrop.remove();
			previousFocus?.focus?.();
			resolve(result);
		};
		// Capture phase: the terminal and other handlers must not see these keys.
		const onKey = (e: KeyboardEvent) => {
			if (e.key === 'Escape') close(false);
			else if (e.key === 'Enter') close(document.activeElement !== cancel);
			else if (e.key === 'Tab') {
				// Keep focus on the two buttons.
				(document.activeElement === ok ? cancel : ok).focus();
			} else return;
			e.preventDefault();
			e.stopPropagation();
		};
		cancel.onclick = () => close(false);
		ok.onclick = () => close(true);
		backdrop.addEventListener('mousedown', (e) => {
			if (e.target === backdrop) close(false);
		});
		document.addEventListener('keydown', onKey, true);
		document.body.append(backdrop);
		ok.focus();
	});
}
