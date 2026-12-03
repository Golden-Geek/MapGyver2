import type { InnerWarpHandle } from './generated/InnerWarpHandle';
import type { Point } from './generated/Point';
import type { Quad } from './generated/Quad';
import type { SurfaceSnapshot } from './generated/SurfaceSnapshot';

type GridHandle = Extract<InnerWarpHandle, { kind: 'Grid' }>;

/** Project the visible spline samples from the pointer immediately, before the next commit. */
export function gridDraft(surface: SurfaceSnapshot, handle: GridHandle, pointer: Point) {
	const { grid, mode } = surface.inner_warp;
	const { x, y, column, row } = handle;
	const guides = surface.warp_guides;
	if (mode !== 'Grid' || x !== grid.x || y !== grid.y || !guides.corners_valid) return null;
	const perspective = homography(surface.definition.quad);
	const offset = grid.offsets[row * (x + 1) + column];
	const destination = perspective?.local(pointer);
	if (!perspective || !destination || !offset || guides.lines.length !== x + y + 2) return null;
	const dx = destination.x - column / x - offset.x;
	const dy = destination.y - row / y - offset.y;
	const wx = cardinal(x, column);
	const wy = cardinal(y, row);
	const lines: Point[][] = [];
	for (const [index, line] of guides.lines.entries()) {
		if (line.length !== 33) return null;
		const horizontal = index <= y;
		const fixed = horizontal ? index : index - y - 1;
		if (fixed !== (horizontal ? row : column)) {
			lines.push(line);
			continue;
		}
		const next: Point[] = [];
		for (const [step, point] of line.entries()) {
			const local = perspective.local(point);
			if (!local) return null;
			const fraction = step / 32;
			const factor = horizontal ? wx(fraction) : wy(fraction);
			const projected =
				factor === 0
					? point
					: perspective.screen({
							x: local.x + dx * factor,
							y: local.y + dy * factor
						});
			if (!projected) return null;
			next.push(projected);
		}
		lines.push(next);
	}
	const outline = [
		...lines[0].slice(0, -1),
		...lines[y + 1 + x].slice(0, -1),
		...lines[y].slice(1).reverse(),
		...lines[y + 1].slice(1).reverse()
	];
	return { lines, outline };
}

/** Keep the warped geometry attached to the perspective quad during corner edits. */
export function warpReprojection(from: Quad, corners: readonly Point[]) {
	if (corners.length !== 4) return null;
	const source = homography(from);
	const target = homography({ corners: [corners[0], corners[1], corners[2], corners[3]] });
	if (!source || !target) return null;
	return (point: Point) => {
		const local = source.local(point);
		return local && target.screen(local);
	};
}

/** A natural cubic with unit displacement at one knot and zero at its peers. */
function cardinal(count: number, knot: number) {
	const diagonal = Array<number>(count + 1).fill(4);
	const second = Array<number>(count + 1).fill(0);
	const basis = (index: number) => Number(index === knot);
	for (let i = 1; i < count; i++) {
		if (i > 1) diagonal[i] -= 1 / diagonal[i - 1];
		second[i] = 6 * (basis(i - 1) - 2 * basis(i) + basis(i + 1)) - second[i - 1] / diagonal[i - 1];
	}
	for (let i = count - 1; i > 0; i--) {
		second[i] = (second[i] - second[i + 1]) / diagonal[i];
	}
	return (unit: number) => {
		const index = Math.min(Math.floor(unit * count), count - 1);
		const b = unit * count - index,
			a = 1 - b;
		return (
			basis(index) * a +
			basis(index + 1) * b +
			((a ** 3 - a) * second[index] + (b ** 3 - b) * second[index + 1]) / 6
		);
	};
}

function homography({ corners: [a, b, c, d] }: Quad) {
	const dx1 = b.x - c.x,
		dx2 = d.x - c.x,
		dx3 = a.x - b.x + c.x - d.x;
	const dy1 = b.y - c.y,
		dy2 = d.y - c.y,
		dy3 = a.y - b.y + c.y - d.y;
	const divisor = dx1 * dy2 - dx2 * dy1;
	if (!Number.isFinite(divisor) || divisor === 0) return null;
	const g = (dx3 * dy2 - dx2 * dy3) / divisor;
	const h = (dx1 * dy3 - dx3 * dy1) / divisor;
	const m = b.x - a.x + g * b.x,
		n = d.x - a.x + h * d.x;
	const p = b.y - a.y + g * b.y,
		q = d.y - a.y + h * d.y;
	return {
		local({ x, y }: Point): Point | null {
			const aa = m - x * g,
				ab = n - x * h,
				ba = p - y * g,
				bb = q - y * h;
			const determinant = aa * bb - ab * ba;
			const u = ((x - a.x) * bb - ab * (y - a.y)) / determinant;
			const v = (aa * (y - a.y) - (x - a.x) * ba) / determinant;
			return Number.isFinite(u) && Number.isFinite(v) && 1 + g * u + h * v > 0
				? { x: u, y: v }
				: null;
		},
		screen({ x, y }: Point): Point | null {
			const w = 1 + g * x + h * y;
			const u = (m * x + n * y + a.x) / w,
				v = (p * x + q * y + a.y) / w;
			return w > 0 && Number.isFinite(u) && Number.isFinite(v) ? { x: u, y: v } : null;
		}
	};
}
