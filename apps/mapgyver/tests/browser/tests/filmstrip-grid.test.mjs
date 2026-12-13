import assert from 'node:assert/strict';
import test from 'node:test';
import { filmFrame, filmTiles } from '../../../ui/src/lib/timeline/filmstrip-grid.ts';

const clip = { start: 2000, offset: 0, length: 6000, fadeIn: 0, fadeOut: 0 };
const samples = (tiles) => tiles.map((tile) => tile.sample);

test('moving an in-view video retains the source-time grid', () => {
	const view = { start: 0, end: 10000 };
	assert.deepEqual(
		samples(filmTiles(clip, view, 950, 'video')),
		samples(filmTiles({ ...clip, start: 3000 }, view, 950, 'video'))
	);
});

test('zooming out looks up a subset of the fine samples; missing fine tiles can use a coarse frame', () => {
	const view = { start: 0, end: 8000 };
	const coarse = filmTiles(clip, view, 700, 'video');
	const fine = filmTiles(clip, view, 1400, 'video');
	assert.ok(coarse.length < fine.length);
	assert.ok(samples(coarse).every((time) => samples(fine).includes(time)));
	const previous = coarse.map((tile) => ({
		time: tile.sample,
		to: tile.to,
		url: 'old-' + tile.sample
	}));
	assert.ok(fine.every((tile) => filmFrame(tile, previous, 0, false)));
	const trimmed = filmTiles({ ...clip, offset: 900 }, view, 1400, 'video')[0];
	assert.ok(!filmFrame(trimmed, previous, 900, false));
});

test('static media use one still and shader samples move with the block', () => {
	const view = { start: 0, end: 10000 };
	assert.deepEqual([...new Set(samples(filmTiles(clip, view, 1000, 'still')))], [0]);
	const shader = filmTiles(clip, view, 1200, 'shader');
	assert.ok(shader.length > 1 && shader.length <= 8);
	assert.equal(shader[0].sample, 0);
	assert.deepEqual(filmTiles({ ...clip, start: 3000 }, view, 1200, 'shader'), shader);
});
