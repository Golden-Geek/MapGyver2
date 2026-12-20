import type { ParamValue, UiRangeConstraint } from 'golden_ui';
import {
	axisDrag,
	clamp,
	minus,
	planeDrag,
	plus,
	ringDrag,
	rotate,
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
	const plane = handle.style === 'center' ? planeDrag(view, start, anchor, axis) : null;
	const delta =
		role === 'rotation'
			? ringDrag(view, start, anchor, axis, handle.wire, point)
			: axisDrag(view, start, anchor, axis, point);
	let previousRotation = object.rotation;
	return {
		param,
		initial,
		value(pointer: V2): SpatialValue {
			if (plane && initial.kind === 'vec3') {
				const displacement = plane(pointer);
				const value = displacement ? plus(initial.value, displacement) : initial.value;
				return { kind: 'vec3', value: value.map((v, i) => bounded(v, range, i as Axis)) as V3 };
			}
			const amount = delta(pointer);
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
				previousRotation = rotate(object.rotation, axis, amount, previousRotation);
				return {
					kind: 'vec3',
					value: previousRotation.map((v, i) =>
						bounded(object.external && i !== 2 ? -v : v, range, i as Axis)
					) as V3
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
