import { invoke } from '@tauri-apps/api/core';
import {
	basis,
	outputCamera,
	project,
	planePoint,
	minus,
	plus,
	dot,
	scale,
	radians,
	type View,
	type V3,
	type V2
} from '../particle/geometry';
import type { Mark, Point } from './references';

type Guide = { form: 'box' | 'sphere' | 'anchor' | 'skip'; center: V3; size: V3; rotation: V3 };
type Target = { id: string; name: string; position: string; scale?: string };
type Camera = { eye: V3; target: V3; roll: number; fov: number };
type Capture = {
	image: string;
	at: string;
	source: number;
	editable: boolean;
	guides: Camera & { items: Guide[] };
	targets: Target[];
};
export type Frame = Omit<Capture, 'image'> & { view: View; preferred: number; guard: unknown };
export type FrameEdit = {
	slot: number;
	parameter: string;
	value: V3;
	before: V3;
	box: Bounds;
	center: V2;
	factor?: number;
	depth: number;
};
type Bounds = { left: number; top: number; width: number; height: number };
const valid = (v: V3) => Array.isArray(v) && v.length === 3 && v.every(Number.isFinite);

export async function captureFrame(
	media: string,
	guard: unknown,
	source: number | undefined,
	signal: AbortSignal
) {
	const id = crypto.randomUUID();
	const cancel = () => {
		void invoke('plugin:mapgyver-media-preview|cancel_stage', { id }).catch(() => undefined);
	};
	signal.throwIfAborted();
	signal.addEventListener('abort', cancel, { once: true });
	try {
		const capture = await invoke<Capture>('plugin:mapgyver-media-preview|freeze_frame', {
			request: { media, guard, id, source }
		});
		signal.throwIfAborted();
		const { image, ...data } = capture;
		const { eye, target, roll, fov, items } = data.guides;
		if (
			!valid(eye) ||
			!valid(target) ||
			!Number.isFinite(roll) ||
			!(fov >= 1 && fov < 180) ||
			items.length !== data.targets.length ||
			items.some(
				(i) =>
					!valid(i.center) ||
					!valid(i.rotation) ||
					!valid(i.size) ||
					!['box', 'sphere', 'anchor', 'skip'].includes(i.form)
			)
		)
			throw Error('Invalid camera guides.');
		const photo = new Image();
		photo.src = 'data:image/jpeg;base64,' + image;
		await photo.decode();
		signal.throwIfAborted();
		const view: View = {
			...outputCamera(eye, target, 0, 0, roll),
			slope: Math.tan((fov * radians) / 2),
			offset: 0,
			viewport: [photo.naturalWidth, photo.naturalHeight]
		};
		const frame: Frame = { ...data, view, preferred: -1, guard };
		return { photo, frame };
	} finally {
		signal.removeEventListener('abort', cancel);
	}
}

export function depthAt(frame: Frame, index: number) {
	const item = frame.guides.items[index];
	return item ? dot(minus(item.center, frame.view.eye), frame.view.basis[2]) : NaN;
}
export function eligible(frame: Frame, slot: number, resize: boolean) {
	const item = frame.guides.items[slot];
	return (
		!!item &&
		item.form !== 'skip' &&
		depthAt(frame, slot) > 0.02 &&
		(!resize ||
			(item.form !== 'anchor' && !!frame.targets[slot].scale && item.size.every((v) => v > 0)))
	);
}
const pixels = (view: View, [x, y]: Point): V2 => [x * view.viewport[0], y * view.viewport[1]];

// Use the actual perspective silhouette of a rotated ellipsoid. For each
// screen axis, a plane through the eye is tangent when (x - k*z)^2
// equals the squared support radius in the direction axis - k*forward.
function bounds(view: View, item: Guide, center: V3, factor = 1): Bounds | null {
	const screen = project(view, center);
	if (!screen) return null;
	if (item.form === 'anchor')
		return { left: screen[0] - 8, top: screen[1] - 8, width: 16, height: 16 };
	const axes = basis(item.rotation).map((axis, i) => scale(axis, (item.size[i] * factor) / 2));
	if (item.form === 'sphere') {
		const delta = minus(center, view.eye),
			forward = view.basis[2],
			z = dot(delta, forward);
		const covariance = (a: V3, b: V3) => axes.reduce((sum, v) => sum + dot(v, a) * dot(v, b), 0);
		const a = z * z - covariance(forward, forward);
		if (a <= 0) return null;
		const range = (axis: V3) => {
			const x = dot(delta, axis),
				b = x * z - covariance(axis, forward),
				c = x * x - covariance(axis, axis);
			const r = Math.sqrt(Math.max(0, b * b - a * c));
			const k = view.viewport[1] / (2 * a * view.slope);
			return [(b - r) * k, (b + r) * k];
		};
		const [l, r] = range(view.basis[0]),
			[b, t] = range(view.basis[1]);
		return {
			left: view.viewport[0] / 2 + l,
			top: view.viewport[1] / 2 - t,
			width: r - l,
			height: t - b
		};
	}
	const points: V2[] = [];
	for (let mask = 0; mask < 8; mask++) {
		const corner = axes.reduce((p, d, i) => plus(p, scale(d, mask & (1 << i) ? 1 : -1)), center);
		const q = project(view, corner);
		if (!q) return null;
		points.push(q);
	}
	const xs = points.map((p) => p[0]),
		ys = points.map((p) => p[1]),
		left = Math.min(...xs),
		top = Math.min(...ys);
	return { left, top, width: Math.max(...xs) - left, height: Math.max(...ys) - top };
}

export function inferTarget(frame: Frame, mark: Mark) {
	const resize = mark.kind === 'block';
	if (eligible(frame, frame.preferred, resize)) return frame.preferred;
	const a = pixels(frame.view, mark.points[0]),
		b = pixels(frame.view, mark.points.at(-1)!);
	const hits: number[] = [];
	frame.guides.items.forEach((g, i) => {
		if (!eligible(frame, i, resize)) return;
		const box = bounds(frame.view, g, g.center);
		if (!box) return;
		if (resize) {
			const p = project(frame.view, g.center)!;
			if (
				p[0] >= Math.min(a[0], b[0]) &&
				p[0] <= Math.max(a[0], b[0]) &&
				p[1] >= Math.min(a[1], b[1]) &&
				p[1] <= Math.max(a[1], b[1])
			)
				hits.push(i);
		} else if (
			a[0] >= box.left - 3 &&
			a[0] <= box.left + box.width + 3 &&
			a[1] >= box.top - 3 &&
			a[1] <= box.top + box.height + 3
		)
			hits.push(i);
	});
	return hits.length === 1 ? hits[0] : -1;
}

export function resolveMark(frame: Frame, mark: Mark): FrameEdit | null {
	const slot = mark.slot ?? -1,
		resize = mark.kind === 'block';
	if (!eligible(frame, slot, resize) || mark.kind === 'pen') return null;
	const { view } = frame,
		guide = frame.guides.items[slot],
		target = frame.targets[slot];
	const start = pixels(view, mark.points[0]),
		end = pixels(view, mark.points.at(-1)!);
	const origin = project(view, guide.center);
	if (!origin) return null;
	if (resize) {
		const w = Math.abs(end[0] - start[0]),
			h = Math.abs(end[1] - start[1]);
		if (Math.min(w, h) < 3) return null;
		// Uniformly fit both drawn dimensions, keeping the object's pivot fixed.
		let low = 0,
			high = 1;
		const fits = (k: number) => {
			const box = bounds(view, guide, guide.center, k);
			return !!box && box.width <= w && box.height <= h;
		};
		while (high < 1e6 && fits(high)) high *= 2;
		for (let i = 0; i < 42; i++) {
			const k = (low + high) / 2;
			if (fits(k)) low = k;
			else high = k;
		}
		const box = bounds(view, guide, guide.center, low);
		if (!box || Math.min(Math.abs(box.width - w), Math.abs(box.height - h)) > 0.01) return null;
		return {
			slot,
			parameter: target.scale!,
			before: guide.size,
			value: scale(guide.size, low),
			box,
			center: origin,
			factor: low,
			depth: depthAt(frame, slot)
		};
	}
	const depth = mark.depth ?? depthAt(frame, slot);
	if (!Number.isFinite(depth) || depth <= 0.02) return null;
	const pixel: V2 = [origin[0] + end[0] - start[0], origin[1] + end[1] - start[1]];
	const normal = view.basis[2];
	const value = planePoint(view, pixel, plus(view.eye, scale(normal, depth)), normal);
	if (!value) return null;
	const center = project(view, value),
		box = bounds(view, guide, value);
	if (!center || !box || Math.hypot(center[0] - pixel[0], center[1] - pixel[1]) > 0.01) return null;
	return { slot, parameter: target.position, before: guide.center, value, box, center, depth };
}
export function verifyFrame(previous: Frame, next: Frame, edit: FrameEdit) {
	const id = previous.targets[edit.slot].id;
	const i = next.targets.findIndex((t) => t.id === id);
	const guide = next.guides.items[i];
	const point = guide && project(next.view, guide.center);
	const box = point && bounds(next.view, guide, guide.center);
	if (!point || !box || next.at !== previous.at) return false;
	return (
		Math.max(
			Math.hypot(edit.center[0] - point[0], edit.center[1] - point[1]),
			Math.abs(box.width - edit.box.width),
			Math.abs(box.height - edit.box.height)
		) < 0.5
	);
}
