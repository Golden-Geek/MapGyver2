export type XY = [number, number];
export type MaskAnchor = { id: string; a: XY; left: XY; right: XY };

export function cubic(a: MaskAnchor, b: MaskAnchor, t: number): XY {
	const s = 1 - t;
	const at = (axis: 0 | 1) =>
		s ** 3 * a.a[axis] +
		3 * s ** 2 * t * a.right[axis] +
		3 * s * t ** 2 * b.left[axis] +
		t ** 3 * b.a[axis];
	return [at(0), at(1)];
}

export function segmentAt(anchors: MaskAnchor[], point: XY, size: XY, tolerance: number) {
	const distance = (position: XY) =>
		((point[0] - position[0]) * size[0]) ** 2 + ((point[1] - position[1]) * size[1]) ** 2;
	let result: { after: string; before: string; t: number } | null = null;
	let nearest = tolerance ** 2;
	for (const [index, a] of anchors.entries()) {
		const b = anchors[(index + 1) % anchors.length];
		const sample = (t: number) => distance(cubic(a, b, t));
		const steps = 48;
		let best = 0;
		let bestDistance = sample(0);
		for (let i = 1; i <= steps; i++) {
			const d = sample(i / steps);
			if (d < bestDistance) {
				best = i;
				bestDistance = d;
			}
		}
		let left = Math.max(0, (best - 1) / steps);
		let right = Math.min(1, (best + 1) / steps);
		for (let i = 0; i < 18; i++) {
			const u = left + (right - left) / 3;
			const v = right - (right - left) / 3;
			if (sample(u) < sample(v)) right = v;
			else left = u;
		}
		const t = (left + right) / 2;
		const d = sample(t);
		if (t > 0.001 && t < 0.999 && d < nearest) {
			nearest = d;
			result = { after: a.id, before: b.id, t };
		}
	}
	return result;
}

export function oppositeTangent(axis: XY, previous: XY): XY {
	const length = Math.hypot(...axis);
	if (length === 0) return previous;
	const ratio = Math.min(Math.hypot(...previous) / length, 8 / Math.max(...axis.map(Math.abs)));
	return [-axis[0] * ratio, -axis[1] * ratio];
}
