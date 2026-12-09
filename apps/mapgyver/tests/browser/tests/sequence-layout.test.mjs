import assert from 'node:assert/strict';
import test from 'node:test';
import {
	overlapRanges,
	sameTiming,
	stableList
} from '../../../ui/src/lib/timeline/sequence-layout.ts';

const clip = (start, end) => ({ start, length: end - start, offset: 0, fadeIn: 0, fadeOut: 0 });

test('overlap markers combine triple coverage and clip to the viewport', () => {
	assert.deepEqual(
		overlapRanges([clip(0, 10), clip(3, 8), clip(6, 12), clip(11, 16)], { start: 5, end: 15 }),
		[
			{ start: 5, end: 10 },
			{ start: 11, end: 12 }
		]
	);
});

test('touching clips do not overlap and adjacent overlap ranges join', () => {
	const view = { start: 0, end: 10 };
	assert.deepEqual(overlapRanges([clip(0, 5), clip(5, 10)], view), []);
	assert.deepEqual(overlapRanges([clip(0, 0.1 + 0.2), clip(0.3, 10)], view), []);
	assert.deepEqual(overlapRanges([clip(0, 5), clip(5, 10), clip(0, 10)], view), [view]);
});

test('playhead feedback does not replace an unchanged clip layout', () => {
	const project = stableList(sameTiming);
	const layout = project([clip(0, 6), clip(3, 10)]);
	assert.equal(project([clip(0, 6), clip(3, 10)]), layout);
	assert.notEqual(project([clip(0, 7), clip(3, 10)]), layout);
});
