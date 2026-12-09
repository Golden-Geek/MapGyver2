import type { MatrixGroupSpan } from '../media/generated/MatrixGroupSpan';
import { gridSize, rowOffset, type projectGrid } from './viewport.ts';

/** Leave ancestor wraps outside the actual row card, including its selection contour. */
export function rowInset(depth: number) {
	return 0.25 + Math.min(depth * 0.8, gridSize.label * 0.4);
}

/** Decorative viewport geometry only; Group membership and intervals come from the backend. */
export function groupRail(
	span: MatrixGroupSpan,
	projection: ReturnType<typeof projectGrid>,
	height: number,
	depth: number
) {
	const origin = projection.rowOrigin - projection.top;
	const start =
		origin + rowOffset({ visible_index: span.start, groups_before: span.start_groups }, projection);
	const end =
		origin + rowOffset({ visible_index: span.end, groups_before: span.end_groups }, projection);
	const first = start + 0.04;
	const last = end - 0.08;
	const top = Math.max(projection.header, first),
		bottom = Math.min(height, last);
	if (bottom <= top) return null;
	const startClipped = first < projection.header,
		endClipped = last > height;
	const spacing = Math.min(0.8, (gridSize.label * 0.4 - 0.4) / Math.max(1, depth + 1));
	const x = 0.08 + span.depth * spacing,
		right = gridSize.label - 0.12 - Math.min(span.depth * 0.04, 0.15),
		radius = Math.min(0.5, (bottom - top) / 2);
	const upper = startClipped ? 0 : radius;
	const lower = endClipped ? 0 : radius;
	// Draw the left accent separately from the full rounded panel. Clip ends straight at the viewport.
	const path =
		(startClipped ? `M${x},${top}` : `M${x + upper},${top} Q${x},${top} ${x},${top + upper}`) +
		` V${bottom - lower}` +
		(endClipped ? '' : ` Q${x},${bottom} ${x + lower},${bottom} H${x + lower + 0.45}`);
	const fill =
		`M${x + upper},${top} H${right - upper}` +
		(startClipped ? '' : ` Q${right},${top} ${right},${top + upper}`) +
		` V${bottom - lower}` +
		(endClipped ? '' : ` Q${right},${bottom} ${right - lower},${bottom}`) +
		` H${x + lower}` +
		(endClipped ? '' : ` Q${x},${bottom} ${x},${bottom - lower}`) +
		` V${top + upper}` +
		(startClipped ? '' : ` Q${x},${top} ${x + upper},${top}`) +
		' Z';
	return { path, fill, top, bottom, x, startClipped, endClipped };
}
