// Run with `npm test` (node --test; Node strips the types).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { appendUnique, byId, removeWhere, replaceWhere } from './lists.ts';

test('appendUnique', () => {
	assert.deepEqual(appendUnique([1, 2], 3), [1, 2, 3]);
	assert.deepEqual(appendUnique([1, 2], 2), [1, 2]);
	const a = [{ id: 1 }];
	assert.deepEqual(appendUnique(a, { id: 1 }, (x, y) => x.id === y.id), [{ id: 1 }]);
	assert.notEqual(appendUnique(a, { id: 2 }), a, 'never mutates');
});

test('removeWhere / replaceWhere', () => {
	const list = [{ id: 1, n: 'a' }, { id: 2, n: 'b' }];
	assert.deepEqual(removeWhere(list, byId(1)), [{ id: 2, n: 'b' }]);
	assert.deepEqual(replaceWhere(list, byId(2), (x) => ({ ...x, n: 'c' })), [{ id: 1, n: 'a' }, { id: 2, n: 'c' }]);
	assert.deepEqual(list[1], { id: 2, n: 'b' }, 'original untouched');
});
