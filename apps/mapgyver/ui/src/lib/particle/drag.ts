import type { ParamValue, UiRangeConstraint } from 'golden_ui';
import {
	axisCoordinate,
	clamp,
	minus,
	planePoint,
	plus,
	project,
	ringDelta,
	ringVector,
	rotate,
	scale,
	type Axis,
	type V2,
	type V3,
	type View
} from './geometry.ts';
import type { Handle } from './gizmos';
import type { SpatialObject } from './scene';

type SpatialValue = Extract<ParamValue, { kind: 'float' | 'vec2' | 'vec3' }>;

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
	if (!param || (initial?.kind !== 'vec3' && initial?.kind !== 'vec2' && initial?.kind !== 'float'))
		return null;
	const { role, index, axis, point } = handle;
	const anchor = role === 'cameraTarget' ? object.cameraTarget : object.position;
	if (!anchor) return null;
	const range = param.data.param.constraints?.range;
	const planeStart = handle.style === 'center' ? planePoint(view, start, anchor, axis) : null;
	const axisStart = axisCoordinate(view, start, anchor, axis);
	let lastVector = role === 'rotation' ? ringVector(view, start, anchor, axis) : null;
	let summedAngle = 0;
	let previousRotation = object.rotation;
	const startScreen = project(view, point);
	const second = project(view, plus(point, axis));
	let dsx = startScreen && second ? second[0] - startScreen[0] : 0;
	let dsy = startScreen && second ? second[1] - startScreen[1] : 0;
	if (role === 'rotation') {
		// Edge-on rings have no unique ray/plane solution. Use the projected tangent at the grab.
		let best = Infinity;
		for (const [a, b] of handle.wire) {
			const p = project(view, a);
			const q = project(view, b);
			if (!p || !q) continue;
			const x = q[0] - p[0],
				y = q[1] - p[1];
			const square = x * x + y * y;
			if (square < 0.1) continue;
			const t = clamp(((start[0] - p[0]) * x + (start[1] - p[1]) * y) / square, 0, 1);
			const distance = Math.hypot(start[0] - p[0] - t * x, start[1] - p[1] - t * y);
			if (distance < best) {
				best = distance;
				dsx = (x * handle.wire.length) / 360;
				dsy = (y * handle.wire.length) / 360;
			}
		}
	}
	return {
		param,
		initial,
		value(pointer: V2): SpatialValue {
			if (planeStart && initial.kind === 'vec3') {
				const at = planePoint(view, pointer, anchor, axis);
				const value = at ? plus(initial.value, minus(at, planeStart)) : initial.value;
				return { kind: 'vec3', value: value.map((v, i) => bounded(v, range, i as Axis)) as V3 };
			}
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
			const change = amount * (handle.gain ?? 1);
			if (initial.kind === 'float')
				return { kind: 'float', value: bounded(initial.value + change, range, 0) };
			if (initial.kind === 'vec2') {
				const value: V2 = [...initial.value];
				const component = index === 1 ? 1 : 0;
				value[component] = bounded(value[component] + change, range, component);
				return { kind: 'vec2', value };
			}
			if (role === 'rotation') {
				previousRotation = rotate(initial.value, axis, amount, previousRotation);
				return {
					kind: 'vec3',
					value: previousRotation.map((v, i) => bounded(v, range, i as Axis)) as V3
				};
			}
			const value: V3 = [...initial.value];
			value[index] = bounded(value[index] + change, range, index);
			return { kind: 'vec3', value };
		}
	};
}

/** Freeze both endpoints at pointer-down. Every sample applies exactly the same world delta
 * to the other endpoint, including the zero delta used when cancelling. */
export function spatialEdit(
	view: View,
	object: SpatialObject,
	handle: Handle,
	start: V2,
	linked: boolean
) {
	const drag = spatialDrag(view, object, handle, start);
	if (!drag) return null;
	const companion =
		linked && handle.role === 'translation'
			? object.params.cameraTarget
			: linked && handle.role === 'cameraTarget'
				? object.params.translation
				: undefined;
	const initial = drag.initial;
	const other = companion?.data.param.value;
	const pair =
		companion && initial.kind === 'vec3' && other?.kind === 'vec3'
			? { param: companion, primary: initial.value, other: other.value }
			: null;
	const sample = (value: SpatialValue) => ({
		values:
			pair && value.kind === 'vec3'
				? [
						value,
						{ kind: 'vec3' as const, value: plus(pair.other, minus(value.value, pair.primary)) }
					]
				: [value]
	});
	return {
		params: pair ? [drag.param, pair.param] : [drag.param],
		initial: sample(initial),
		value: (pointer: V2) => sample(drag.value(pointer))
	};
}
