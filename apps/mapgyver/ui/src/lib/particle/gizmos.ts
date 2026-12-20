import {
	axes,
	axisHandle,
	dot,
	length,
	localAxes,
	minus,
	normalize,
	plus,
	project,
	rotationRings,
	scale,
	worldPerPixel,
	type Axis,
	type V3,
	type View
} from './geometry';
import { roleEnabled, type Role, type SpatialObject, type Wire } from './scene';
import { axisColors } from './viewport-icons';

export const tools = [
	{ id: 'move', label: 'Move', key: 'W' },
	{ id: 'rotate', label: 'Rotate', key: 'E' },
	{ id: 'scale', label: 'Scale', key: 'R' }
] as const;
export type Tool = (typeof tools)[number]['id'];
export type RotationSpace = 'world' | 'local';
export const rotationSpaces = [
	{ id: 'local', label: 'Local' },
	{ id: 'world', label: 'Global' }
] as const satisfies readonly { id: RotationSpace; label: string }[];
const axisNames = ['X', 'Y', 'Z'];
const planeColor = '#f9dc88';
const radiusColor = '#e5c4ff';

export interface Handle {
	key: string;
	label: string;
	role: Role;
	index: Axis;
	axis: V3;
	point: V3;
	wire: Wire[];
	color: string;
	style: 'arrow' | 'center' | 'ring' | 'cube' | 'surface';
	gain?: number;
}

export function handles(
	object: SpatialObject,
	view: View,
	tool: Tool,
	space: RotationSpace
): Handle[] {
	const at = object.position;
	const pixel = worldPerPixel(view, at);
	const size = 56 * pixel;
	const [right, , forward] = view.basis;
	const local = localAxes(object.rotation);
	const result: Handle[] = [];
	const linear = (
		role: Role,
		index: Axis,
		axis: V3,
		distance: number,
		style: Handle['style'],
		{
			anchor = at,
			key = `${role}-${axisNames[index]}`,
			label,
			color = axisColors[index],
			gain = 1
		}: {
			anchor?: V3;
			key?: string;
			label: string;
			color?: string;
			gain?: number;
		}
	) => {
		const point = axisHandle(view, anchor, axis, distance);
		if (!point) return;
		result.push({
			key,
			label,
			role,
			index,
			axis,
			point,
			style,
			color,
			gain,
			wire: style === 'surface' ? [] : [[anchor, point]]
		});
	};
	const move = (role: 'translation' | 'cameraTarget', anchor: V3) => {
		if (!roleEnabled(object, role)) return;
		const target = role === 'cameraTarget';
		const name = target ? ' target' : object.kind === 'camera' ? ' camera' : '';
		for (const index of [0, 1, 2] as const)
			linear(
				role,
				index,
				target ? scale(axes[index], -1) : axes[index],
				target ? 48 * worldPerPixel(view, anchor) : size,
				'arrow',
				{ anchor, label: `Move${name} ${axisNames[index]}`, gain: target ? -1 : 1 }
			);
		result.push({
			key: `${role}-view`,
			label: `Move${name} in camera plane`,
			role,
			index: 0,
			axis: forward,
			point: anchor,
			wire: [],
			color: target ? '#9abaff' : planeColor,
			style: 'center'
		});
	};
	if (tool === 'move') {
		move('translation', at);
		if (object.cameraTarget) move('cameraTarget', object.cameraTarget);
	}
	if (tool === 'rotate' && roleEnabled(object, 'rotation')) {
		const directions = space === 'local' ? local : axes;
		const { inner, outer } = rotationRings(view, at, directions);
		const ringHandle = (
			key: string,
			label: string,
			axis: V3,
			index: Axis,
			points: V3[],
			marker: number,
			color: string
		) => {
			result.push({
				key,
				label,
				role: 'rotation',
				index,
				axis,
				point: points[marker],
				style: 'ring',
				color,
				wire: points.map((point, i) => [point, points[(i + 1) % points.length]])
			});
		};
		for (const index of [0, 1, 2] as const)
			ringHandle(
				`rotation-${axisNames[index]}`,
				`Rotate ${axisNames[index]} (${space === 'world' ? 'global' : 'local'})`,
				directions[index],
				index,
				inner[index],
				[7, 45, 28][index],
				axisColors[index]
			);
		ringHandle('rotation-view', 'Rotate in camera plane', forward, 0, outer, 12, planeColor);
	}
	if (tool !== 'scale') return result;

	const dimensions = (role: 'extent' | 'plane', values: number[]) => {
		if (!roleEnabled(object, role)) return;
		for (let i = 0; i < values.length; i++) {
			const index = i as Axis;
			for (const sign of [-1, 1]) {
				linear(
					role,
					index,
					scale(local[index], sign),
					Math.max(12 * pixel, values[i] / 2),
					'cube',
					{
						key: `${role}-${axisNames[index]}${sign < 0 ? '-negative' : ''}`,
						label: `Scale ${axisNames[index]} ${sign > 0 ? 'positive' : 'negative'} ${role === 'extent' ? 'face' : 'edge'}`,
						gain: 2 / (object.unitExtent?.[index] ?? 1)
					}
				);
			}
		}
	};
	dimensions('extent', object.extent);
	dimensions('plane', object.planeSize);
	if (roleEnabled(object, 'meshScale')) {
		const radius = object.meshTorus ? object.torusInner + 2 * object.torusTube : 1;
		linear('meshScale', 0, right, Math.max(12 * pixel, radius * object.meshScale), 'cube', {
			label: 'Scale mesh uniformly',
			gain: radius > 0 ? 1 / radius : 1
		});
	}
	if (roleEnabled(object, 'radius')) {
		// Put the radius handle on the apparent silhouette, including perspective foreshortening.
		const eyeOffset = minus(view.eye, at);
		const depth = dot(eyeOffset, scale(forward, -1));
		const effectiveEye = plus(scale(eyeOffset, view.slope), scale(forward, -view.offset));
		const distance = length(effectiveEye);
		const toward = distance ? scale(effectiveEye, 1 / distance) : scale(forward, -1);
		const lateral = normalize(minus(right, scale(toward, dot(right, toward))));
		const cosine = distance ? Math.min(0.95, (view.slope * object.radius) / distance) : 0;
		const axis = plus(scale(lateral, Math.sqrt(1 - cosine * cosine)), scale(toward, cosine));
		linear('radius', 0, depth > 0 ? axis : right, Math.max(12 * pixel, object.radius), 'surface', {
			label: 'Scale sphere radius',
			color: radiusColor
		});
	}
	if (roleEnabled(object, 'patternSize') && object.pattern) {
		const line = object.pattern.shape === 'Line';
		linear(
			'patternSize',
			0,
			local[0],
			Math.max(12 * pixel, object.pattern.size / (line ? 2 : 1)),
			line ? 'cube' : 'surface',
			{
				label: 'Scale group pattern',
				color: radiusColor,
				gain: line ? 2 : 1
			}
		);
	}
	if (roleEnabled(object, 'torusInner'))
		linear('torusInner', 0, local[0], Math.max(12 * pixel, object.torusInner), 'surface', {
			label: 'Scale torus inner radius',
			color: radiusColor
		});
	if (roleEnabled(object, 'torusTube'))
		linear(
			'torusTube',
			1,
			local[1],
			Math.max(18 * pixel, object.torusInner + 2 * object.torusTube),
			'surface',
			{
				label: 'Scale torus tube radius',
				color: axisColors[1],
				gain: 0.5
			}
		);
	// If face centers coincide exactly in a straight-on view, keep the nearer face.
	return result
		.sort((a, b) => dot(minus(a.point, b.point), forward))
		.filter((handle, i, sorted) => {
			const p = project(view, handle.point)!;
			return !sorted.slice(0, i).some((other) => {
				const q = project(view, other.point)!;
				return Math.hypot(p[0] - q[0], p[1] - q[1]) < 6;
			});
		});
}
