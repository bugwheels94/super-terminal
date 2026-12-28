// Run with `npm test` (node --test; Node strips the types).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { hostKeyAction, type KeyContext, type KeyEventLike } from './keys.ts';

const mac: KeyContext = { mac: true, legacy: true };
const macKitty: KeyContext = { mac: true, legacy: false };
const linux: KeyContext = { mac: false, legacy: true };

/** `press('Cmd+Shift+a')`: modifiers then the key. */
function press(combo: string, code?: string): KeyEventLike {
	const parts = combo.split('+');
	const key = parts.length > 1 && parts.at(-1) === '' ? '+' : parts.at(-1)!;
	const mods = new Set(parts.slice(0, -1));
	return {
		key,
		code,
		altKey: mods.has('Option') || mods.has('Alt'),
		ctrlKey: mods.has('Ctrl'),
		metaKey: mods.has('Cmd'),
		shiftKey: mods.has('Shift'),
	};
}

test('Option types characters on macOS', () => {
	assert.deepEqual(hostKeyAction(press('Option+å'), mac), { send: 'å' });
	assert.deepEqual(hostKeyAction(press('Option+Shift+Å'), mac), { send: 'Å' });
	assert.deepEqual(hostKeyAction(press('Option+å'), macKitty), { send: 'å' });
	// Elsewhere Alt is Alt: the encoder sends ESC a.
	assert.equal(hostKeyAction(press('Alt+a'), linux), undefined);
});

test('Option+Left/Right move by word on macOS', () => {
	assert.deepEqual(hostKeyAction(press('Option+ArrowLeft'), mac), { send: '\x1bb' });
	assert.deepEqual(hostKeyAction(press('Option+ArrowRight'), mac), { send: '\x1bf' });
	// Programs with the kitty protocol get the real key.
	assert.equal(hostKeyAction(press('Option+ArrowLeft'), macKitty), undefined);
	assert.equal(hostKeyAction(press('Option+Shift+ArrowLeft'), mac), undefined);
});

test('Cmd shortcuts belong to the app', () => {
	for (const combo of ['Cmd+a', 'Cmd+k', 'Cmd+Shift+K', 'Cmd+1', 'Cmd+ArrowLeft', 'Cmd+Option+i']) {
		assert.equal(hostKeyAction(press(combo), mac), 'decline', combo);
		assert.equal(hostKeyAction(press(combo), macKitty), 'decline', combo);
	}
	// Copy, paste and cut stay with the view.
	for (const combo of ['Cmd+c', 'Cmd+v', 'Cmd+x', 'Cmd+Shift+C']) {
		assert.equal(hostKeyAction(press(combo), mac), undefined, combo);
	}
	// Other Cmd keys go on to the program as xterm.js sent them.
	assert.equal(hostKeyAction(press('Cmd+Home'), mac), undefined);
	assert.deepEqual(hostKeyAction(press('Cmd+Enter'), mac), { send: '\r' });
	assert.deepEqual(hostKeyAction(press('Cmd+Tab'), mac), { send: '\t' });
});

test('Shift+PageUp/PageDown scroll the view', () => {
	assert.deepEqual(hostKeyAction(press('Shift+PageUp'), mac), { scroll: -1 });
	assert.deepEqual(hostKeyAction(press('Shift+PageDown'), macKitty), { scroll: 1 });
	assert.deepEqual(hostKeyAction(press('Shift+PageDown'), linux), { scroll: 1 });
	assert.equal(hostKeyAction(press('PageUp'), mac), undefined);
	assert.equal(hostKeyAction(press('Ctrl+Shift+PageUp'), mac), undefined);
});

test('modified Enter, Tab and Escape send what shells bind', () => {
	for (const ctx of [mac, linux]) {
		assert.deepEqual(hostKeyAction(press('Shift+Enter'), ctx), { send: '\r' });
		assert.deepEqual(hostKeyAction(press('Ctrl+Enter'), ctx), { send: '\r' });
		assert.deepEqual(hostKeyAction(press('Ctrl+Tab'), ctx), { send: '\t' });
		assert.deepEqual(hostKeyAction(press('Ctrl+Shift+Tab'), ctx), { send: '\x1b[Z' });
		assert.deepEqual(hostKeyAction(press('Shift+Escape'), ctx), { send: '\x1b' });
		assert.deepEqual(hostKeyAction(press('Ctrl+['), ctx), { send: '\x1b' });
		// Plain keys are the encoder's.
		assert.equal(hostKeyAction(press('Enter'), ctx), undefined);
		assert.equal(hostKeyAction(press('Tab'), ctx), undefined);
		assert.equal(hostKeyAction(press('Shift+Tab'), ctx), undefined);
	}
	assert.deepEqual(hostKeyAction(press('Alt+Shift+Enter'), linux), { send: '\x1b\r' });
	assert.deepEqual(hostKeyAction(press('Ctrl+Option+“', 'BracketLeft'), mac), { send: '\x1b\x1b' });
	// With the kitty protocol the program wants them reported as they are.
	assert.equal(hostKeyAction(press('Shift+Enter'), macKitty), undefined);
	assert.equal(hostKeyAction(press('Ctrl+['), macKitty), undefined);
});

test('Ctrl+Shift+<character> sends nothing in legacy mode', () => {
	for (const combo of ['Ctrl+Shift+A', 'Ctrl+Shift+!', 'Ctrl+Shift+{', 'Ctrl+Shift+ ']) {
		assert.equal(hostKeyAction(press(combo), mac), 'decline', combo);
	}
	assert.equal(hostKeyAction(press('Ctrl+Shift+A'), macKitty), undefined);
	assert.equal(hostKeyAction(press('Ctrl+a'), mac), undefined);
});
