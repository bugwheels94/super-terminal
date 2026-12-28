// Run with `npm test` (node --test; Node strips the types).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { shellQuote } from './upload.ts';

test('shellQuote', () => {
	assert.equal(shellQuote('/home/me/.config/super-terminal/uploads/ab12cd-shot.png'), '/home/me/.config/super-terminal/uploads/ab12cd-shot.png');
	assert.equal(shellQuote('/Users/Jane Doe/x.png'), "'/Users/Jane Doe/x.png'");
	assert.equal(shellQuote("/tmp/it's.png"), "'/tmp/it'\\''s.png'");
});
