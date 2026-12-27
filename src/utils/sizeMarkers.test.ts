// Run with `npm test` (node --test; Node strips the types).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { splitAtSizes } from './sizeMarkers.ts';

const marker = (cols: number, rows: number) => `\x1b]7807;${cols};${rows}\x07`;

test('splitAtSizes', () => {
	assert.deepEqual(splitAtSizes(''), []);
	// No markers (output saved before they existed).
	assert.deepEqual(splitAtSizes('abc'), [{ data: 'abc' }]);
	assert.deepEqual(splitAtSizes(`${marker(80, 24)}ab${marker(120, 30)}cd`), [
		{ size: { cols: 80, rows: 24 }, data: 'ab' },
		{ size: { cols: 120, rows: 30 }, data: 'cd' },
	]);
	// Output before the first marker keeps the view's size; a trailing marker still resizes.
	assert.deepEqual(splitAtSizes(`ab${marker(100, 40)}`), [
		{ data: 'ab' },
		{ size: { cols: 100, rows: 40 }, data: '' },
	]);
	// Other escape sequences are left alone.
	assert.deepEqual(splitAtSizes('\x1b]133;A\x07x'), [{ data: '\x1b]133;A\x07x' }]);
});
