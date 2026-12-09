import assert from 'node:assert/strict';
import test from 'node:test';
import {
	boxCorners,
	editSequenceBox,
	layerSpace,
	type SequenceBox
} from '../sequence-placement.ts';

const box: SequenceBox = {
	position: { x: 25, y: 30 },
	size: { width: 120, height: 50 },
	rotation: 30,
	fit: 'Fit'
};
const close = (actual: { x: number; y: number }, expected: { x: number; y: number }) => {
	assert.ok(Math.abs(actual.x - expected.x) < 1e-8);
	assert.ok(Math.abs(actual.y - expected.y) < 1e-8);
};

test('layer projection matches Fit letterboxing and its inverse recovers clip coordinates', () => {
	const fitted = layerSpace({ ...box, rotation: 0 }, { width: 160, height: 80 });
	close(fitted.project({ x: 0, y: 0 }), { x: 35, y: 30 });
	for (const fit of ['Fit', 'Fill', 'Stretch'] as const) {
		const space = layerSpace({ ...box, fit }, { width: 160, height: 80 });
		close(space.unproject(space.project({ x: 70, y: 23 })), { x: 70, y: 23 });
	}
});

test('resizing a rotated clip keeps the opposite corner anchored', () => {
	const corners = boxCorners(box);
	const next = editSequenceBox(box, { corner: 2 }, corners[2], {
		x: corners[2].x + 25,
		y: corners[2].y + 11
	});
	assert.notEqual(next.size.width, box.size.width);
	close(boxCorners(next)[0], corners[0]);
});
