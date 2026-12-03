import assert from 'node:assert/strict';
import { test } from 'node:test';
import { gridDraft, warpReprojection } from '../grid-draft.ts';
import type { Point } from '../generated/Point';
import type { SurfaceSnapshot } from '../generated/SurfaceSnapshot';
import { noInnerWarp } from './warp-fixture.ts';

test('a pending grid drag moves the crossing and the curved edge through perspective', () => {
	const project = (x: number, y: number): Point => ({ x: x / (1 + y), y: y / (1 + y) });
	const surface: SurfaceSnapshot = {
		reference: { screen: 'screen', surface: 'surface' },
		label: 'Surface',
		mapping_valid: true,
		...noInnerWarp(),
		definition: {
			source: null,
			crop: { x: 0, y: 0, width: 1, height: 1 },
			quad: { corners: [project(0, 0), project(1, 0), project(1, 1), project(0, 1)] },
			opacity: 1,
			enabled: true,
			calibration: 'Off'
		}
	};
	surface.inner_warp.mode = 'Grid';
	const lines = [0, 0.5, 1].map((y) => Array.from({ length: 33 }, (_, i) => project(i / 32, y)));
	lines.push(...[0, 0.5, 1].map((x) => Array.from({ length: 33 }, (_, i) => project(x, i / 32))));
	surface.warp_guides.lines = lines;
	const pointer = project(0.55, 0.2);
	const draft = gridDraft(surface, { kind: 'Grid', x: 2, y: 2, column: 1, row: 0 }, pointer);
	assert(draft);
	const near = (a: Point, b: Point) => assert(Math.hypot(a.x - b.x, a.y - b.y) < 1e-10);
	near(draft.lines[0][16], pointer);
	near(draft.lines[4][0], pointer);
	near(draft.outline[16], pointer);
	near(draft.lines[0][8], project(0.25 + 0.05 * 0.6875, 0.2 * 0.6875));
	assert.equal(draft.lines[1], lines[1]);
	assert.equal(draft.lines[5], lines[5]);
	assert.deepEqual(surface.warp_guides.lines[0][16], project(0.5, 0));

	const corner = project(0.1, 0.1);
	const moved = gridDraft(surface, { kind: 'Grid', x: 2, y: 2, column: 0, row: 0 }, corner);
	assert(moved);
	near(moved.lines[0][0], corner);
	near(moved.lines[3][0], corner);
	near(moved.outline[0], corner);
	near(moved.outline[32], surface.definition.quad.corners[1]);

	const shift = ({ x, y }: Point): Point => ({ x: x + 0.1, y: y + 0.2 });
	const reprojection = warpReprojection(
		surface.definition.quad,
		surface.definition.quad.corners.map(shift)
	);
	assert(reprojection);
	near(reprojection(moved.outline[0])!, shift(corner));
});
