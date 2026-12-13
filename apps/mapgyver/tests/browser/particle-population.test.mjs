import { test } from 'node:test';
import assert from 'node:assert/strict';
import { populationFrame, populationSummary } from './particle-population.mjs';

const editor = ((1n << 62n) + 99n).toString();
const owners = [
	{ pass: 2, target: 10, stage: 'Procedure' },
	{ pass: 3, target: 11, stage: 'Procedure' }
];
const steps = [
	{ pass: 3, storage: 'b', elements: 73 },
	{ pass: 2, storage: 'a', elements: 74 }
];
function fixture() {
	const passes = owners.map((Render) => ({ work: { Render } }));
	for (const target of [editor, 72]) {
		const view = {
			pass: target === editor ? 4 : 5,
			target,
			width: target === editor ? 1280 : 1920,
			height: target === editor ? 720 : 1080
		};
		passes.push({ work: { Render: { ...view, stage: { Raster: 'Sprites' } } } });
		for (const [index, owner] of owners.entries()) {
			const n = 65 - index;
			passes.push({
				work: { Render: { ...view, stage: { Counters: owner.target } } },
				counters: [n, target === editor ? 3 : n, 5, 5]
			});
		}
	}
	return passes;
}

test('camera counts exclude controls and count replacement once across unequal pools', () => {
	const prior = new Map([
		['a', 65],
		['b', 64]
	]);
	const first = populationFrame(fixture(), steps, prior);
	assert.deepEqual(first, {
		submitted: 129,
		live: 129,
		inView: 129,
		editorInView: 6,
		births: 10,
		expired: 10
	});
	const later = fixture().filter((p) => p.work.Render.target !== editor);
	later.at(-1).counters = [62, 0, 0, 2];
	const second = populationFrame(later, steps, prior);
	assert.deepEqual(second, { submitted: 129, live: 127, inView: 65, births: 5, expired: 7 });
	assert.deepEqual(
		[...prior],
		[
			['a', 65],
			['b', 62]
		]
	);
	const summary = populationSummary([first, second]);
	assert.deepEqual(summary.live, { samples: 2, min: 127, max: 129 });
	assert.deepEqual(summary.editorInView, { samples: 1, min: 6, max: 6 });
	assert.deepEqual(summary.births, { samples: 2, min: 5, max: 10, total: 15 });
});

test('missing, duplicate, inconsistent and misattributed GPU counts fail closed', () => {
	for (const edit of [
		(p) => p.pop(),
		(p) => p.push(p.at(-1)),
		(p) => {
			p[0].work.Render.pass = 8;
		},
		(p) => {
			p[3].work.Render.stage.Counters = 11;
		},
		(p) => {
			p[3].work.Render.width = 1;
		},
		(p) => {
			p[3].work.Render.pass = 5;
		},
		(p) => {
			delete p[3].counters;
		},
		(p) => {
			p[3].counters[2]++;
		},
		(p) => {
			p[3].counters[1] = -1;
		},
		(p) => {
			p[3].counters[1] = 0.1;
		},
		(p) => {
			p.at(-1).counters[1] = 65;
		},
		(p) => {
			p.at(-1).counters[0] = 63;
		},
		(p) => {
			p[3].counters[3]++;
			p[6].counters[3]++;
		}
	]) {
		const passes = fixture();
		edit(passes);
		assert.throws(() =>
			populationFrame(
				passes,
				steps,
				new Map([
					['a', 65],
					['b', 64]
				])
			)
		);
	}
});
