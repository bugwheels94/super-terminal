/**
 * Minimal error toast for failures that would otherwise go unnoticed (a button that
 * "does nothing"). Plain DOM, no React state, so it works from any callback.
 */
const TOAST_MS = 6000;

function container() {
	let el = document.getElementById('toasts');
	if (!el) {
		el = document.createElement('div');
		el.id = 'toasts';
		Object.assign(el.style, {
			position: 'fixed',
			right: '16px',
			bottom: '16px',
			zIndex: '20000',
			display: 'flex',
			flexDirection: 'column',
			gap: '8px',
			maxWidth: '420px',
		});
		document.body.appendChild(el);
	}
	return el;
}

export function showError(message: string) {
	show(message, '#e5534b', TOAST_MS);
}

/** Short confirmation ("Copied 12 lines"). */
export function showInfo(message: string) {
	show(message, '#3daee9', 2500);
}

function show(message: string, accent: string, ms: number) {
	const toast = document.createElement('div');
	toast.setAttribute('role', 'alert');
	toast.textContent = message;
	Object.assign(toast.style, {
		background: '#2b2b2b',
		color: '#fff',
		borderLeft: `4px solid ${accent}`,
		borderRadius: '6px',
		padding: '10px 14px',
		font: '13px system-ui, sans-serif',
		boxShadow: '0 6px 16px rgba(0,0,0,.25)',
		cursor: 'pointer',
	});
	toast.onclick = () => toast.remove();
	container().appendChild(toast);
	setTimeout(() => toast.remove(), ms);
}

/** `.catch(reportError("Could not connect"))`: log the error and show it. */
export function reportError(context: string) {
	return (error: unknown) => {
		console.error(context, error);
		const detail = error instanceof Error ? error.message : String(error ?? '');
		showError(detail ? `${context}: ${detail}` : context);
	};
}
