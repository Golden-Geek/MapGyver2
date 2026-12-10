import type { ParamValue, UiRangeConstraint } from 'golden_ui';
import {
	axisCoordinate,
	clamp,
	cross,
	minus,
	plus,
	project,
	radians,
	ringDelta,
	ringVector,
	scale,
	type Axis,
	type V2,
	type V3,
	type View
} from './geometry';
import type { Handle, SpatialObject } from './scene';

type SpatialValue = Extract<ParamValue, { kind: 'float' | 'vec3' }>;

const bounded = (value: number, range: UiRangeConstraint | undefined, index: Axis) =>
	clamp(
		value,
		(range?.kind === 'components' ? range.min?.[index] : range?.min) ?? -Infinity,
		(range?.kind === 'components' ? range.max?.[index] : range?.max) ?? Infinity
	);

/** Freeze the view and authored transform at pointer-down. Sample the live pointer in that
 * space, so moving the gizmo itself cannot change the units or axes of the edit. */
export function spatialDrag(view: View, object: SpatialObject, handle: Handle, start: V2) {
	const param = object.params[handle.role];
	const initial = param?.data.param.value;
	if (!param || (initial?.kind !== 'vec3' && initial?.kind !== 'float')) return null;
	const { role, index, axis, point } = handle;
	const anchor = object.position;
	const range = param.data.param.constraints?.range;
	const axisStart = axisCoordinate(view, start, anchor, axis);
	let lastVector = role === 'rotation' ? ringVector(view, start, anchor, axis) : null;
	let summedAngle = 0;
	const startScreen = project(view, point);
	const unitOffset = role === 'rotation' ? scale(cross(axis, minus(point, anchor)), radians) : axis;
	const second = project(view, plus(point, unitOffset));
	const dsx = startScreen && second ? second[0] - startScreen[0] : 0;
	const dsy = startScreen && second ? second[1] - startScreen[1] : 0;
	return {
		param,
		initial,
		value(pointer: V2): SpatialValue {
			const screenDelta =
				((pointer[0] - start[0]) * dsx + (pointer[1] - start[1]) * dsy) /
				Math.max(0.08, dsx * dsx + dsy * dsy);
			let amount = screenDelta;
			if (role === 'rotation' && lastVector) {
				const next = ringVector(view, pointer, anchor, axis);
				if (next) {
					summedAngle += ringDelta(lastVector, next, axis);
					lastVector = next;
				}
				amount = summedAngle;
			} else if (role !== 'rotation' && axisStart !== null) {
				const at = axisCoordinate(view, pointer, anchor, axis);
				if (at !== null) amount = at - axisStart;
			}
			if (initial.kind === 'float')
				return { kind: 'float', value: bounded(initial.value + amount, range, 0) };
			const vector: V3 = [...initial.value];
			vector[index] = bounded(vector[index] + amount * (role === 'extent' ? 2 : 1), range, index);
			return { kind: 'vec3', value: vector };
		}
	};
}
