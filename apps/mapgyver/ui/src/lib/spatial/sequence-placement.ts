import type { Extent2D } from '../media/generated/Extent2D';
import type { MediaFitMode } from '../media/generated/MediaFitMode';
import type { Point } from '../media/generated/Point';

export type SequenceBox = { position: Point; size: Extent2D; rotation: number; fit: MediaFitMode };
export type SequenceMode = 'move' | 'rotate' | { corner: number };
const signs = [
	[-1, -1],
	[1, -1],
	[1, 1],
	[-1, 1]
];
const add = (a: Point, b: Point) => ({ x: a.x + b.x, y: a.y + b.y });
const subtract = (a: Point, b: Point) => ({ x: a.x - b.x, y: a.y - b.y });
const radians = (degrees: number) => (degrees * Math.PI) / 180;
const rotate = (p: Point, degrees: number) => {
	const angle = radians(degrees),
		sin = Math.sin(angle),
		cos = Math.cos(angle);
	return { x: p.x * cos - p.y * sin, y: p.x * sin + p.y * cos };
};
export const centerOf = (box: SequenceBox) =>
	add(box.position, { x: box.size.width / 2, y: box.size.height / 2 });
export const boxPoint = (box: SequenceBox, x: number, y: number) =>
	add(centerOf(box), rotate({ x: x * box.size.width, y: y * box.size.height }, box.rotation));
export const boxCorners = (box: SequenceBox) => signs.map(([x, y]) => boxPoint(box, x / 2, y / 2));

/** Match the layer compositing pass. Clip values are always expressed in the layer's
 * untransformed canvas, even when its visible result is rotated, fitted, or stretched. */
export function layerSpace(layer: SequenceBox | null, canvas: Extent2D) {
	if (!layer) return { project: (p: Point) => p, unproject: (p: Point) => p };
	let sx = layer.size.width / canvas.width,
		sy = layer.size.height / canvas.height;
	if (layer.fit !== 'Stretch') sx = sy = (layer.fit === 'Fit' ? Math.min : Math.max)(sx, sy);
	const center = centerOf(layer);
	const project = (p: Point) =>
		add(
			center,
			rotate(
				{
					x: (p.x - canvas.width / 2) * sx,
					y: (p.y - canvas.height / 2) * sy
				},
				layer.rotation
			)
		);
	const unproject = (p: Point) => {
		const local = rotate(subtract(p, center), -layer.rotation);
		return { x: local.x / sx + canvas.width / 2, y: local.y / sy + canvas.height / 2 };
	};
	return { project, unproject };
}

export function editSequenceBox(
	box: SequenceBox,
	mode: SequenceMode,
	start: Point,
	point: Point
): SequenceBox {
	const delta = subtract(point, start);
	if (mode === 'move') return { ...box, position: add(box.position, delta) };
	const center = centerOf(box);
	if (mode === 'rotate') {
		const angle = (p: Point) => Math.atan2(p.y - center.y, p.x - center.x);
		const degrees = box.rotation + ((angle(point) - angle(start)) * 180) / Math.PI;
		return { ...box, rotation: Math.round(((((degrees % 360) + 540) % 360) - 180) * 10) / 10 };
	}
	const [x, y] = signs[mode.corner];
	const local = rotate(delta, -box.rotation);
	const clamp = (value: number) => Math.max(1, Math.min(16384, Math.round(value)));
	const size = {
		width: clamp(box.size.width + x * local.x),
		height: clamp(box.size.height + y * local.y)
	};
	const moved = add(
		center,
		rotate(
			{
				x: (x * (size.width - box.size.width)) / 2,
				y: (y * (size.height - box.size.height)) / 2
			},
			box.rotation
		)
	);
	return { ...box, size, position: { x: moved.x - size.width / 2, y: moved.y - size.height / 2 } };
}
