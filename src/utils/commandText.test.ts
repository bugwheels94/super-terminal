// Run with `npm test` (node --test; Node strips the types).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { nextStart, outputText, previousStart, toViewRows } from './commandText.ts';

test('previousStart', () => {
	const starts = [3, 10, 25];
	// Scrolled up: the closest command above the top line.
	assert.equal(previousStart(starts, { viewportY: 20, atBottom: false }), 10);
	assert.equal(previousStart(starts, { viewportY: 10, atBottom: false }), 3);
	assert.equal(previousStart(starts, { viewportY: 2, atBottom: false }), undefined);
	// At the bottom: the latest command, even when it's visible.
	assert.equal(previousStart(starts, { viewportY: 22, atBottom: true }), 25);
	// Jumped to 25 but the view couldn't move (near the bottom): step on from 25.
	const stuck = { viewportY: 22, atBottom: true, lastJump: { line: 25, viewportY: 22 } };
	assert.equal(previousStart(starts, stuck), 10);
	// Scrolled since the jump: the view decides again.
	assert.equal(previousStart(starts, { ...stuck, viewportY: 5, atBottom: false }), 3);
	assert.equal(previousStart([], { viewportY: 0, atBottom: true }), undefined);
});

test('nextStart', () => {
	const starts = [3, 10, 25];
	assert.equal(nextStart(starts, { viewportY: 3, atBottom: false }), 10);
	assert.equal(nextStart(starts, { viewportY: 4, atBottom: false }), 10);
	assert.equal(nextStart(starts, { viewportY: 25, atBottom: true }), undefined);
	assert.equal(nextStart(starts, { viewportY: 8, atBottom: false, lastJump: { line: 10, viewportY: 8 } }), 25);
});

test('outputText joins wrapped lines and drops trailing blanks', () => {
	const text = outputText([
		{ text: 'first ', wrapped: false },
		{ text: 'half', wrapped: true },
		{ text: 'second   ', wrapped: false },
		{ text: '', wrapped: false },
		{ text: '', wrapped: false },
	]);
	assert.equal(text, 'first half\nsecond');
});

test('outputText removes the zsh end-of-output marker', () => {
	assert.equal(outputText([{ text: 'a', wrapped: false }, { text: 'b%', wrapped: false }], true), 'a\nb');
	assert.equal(outputText([{ text: '100%', wrapped: false }], false), '100%');
	assert.equal(outputText([{ text: '%', wrapped: false }], true), '');
});

test('toViewRows', () => {
	const marks = { total: 100, commands: [{ prompt: 2, output: 3 }, { prompt: 50, output: null }, { prompt: 90, output: 91 }] };
	// Same buffer: unchanged.
	assert.deepEqual(toViewRows(marks, 100), [
		{ prompt: 2, output: 3, eolMark: false },
		{ prompt: 50, output: undefined, eolMark: false },
		{ prompt: 90, output: 91, eolMark: false },
	]);
	// The view kept 10 fewer old rows: same rows counted from the bottom; the first is gone.
	assert.deepEqual(toViewRows(marks, 90).map((c) => c.prompt), [40, 80]);
	// It kept more.
	assert.deepEqual(toViewRows(marks, 105)[0], { prompt: 7, output: 8, eolMark: false });
	// zsh's marker is passed on.
	assert.equal(toViewRows({ total: 5, commands: [{ prompt: 0, output: 1, eolMark: true }] }, 5)[0].eolMark, true);
});
