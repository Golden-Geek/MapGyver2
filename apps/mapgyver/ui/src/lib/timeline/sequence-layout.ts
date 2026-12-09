import type { BlockTiming, TimeView } from 'golden_timeline_ui';

/** Use the same whole-frame source bound as the trim handles. */
export function clipTrimEdges(timing: BlockTiming, fullLength: number | undefined) {
	const epsilon = 1e-6;
	return {
		left: timing.offset > epsilon,
		right: fullLength != null && Number.isFinite(fullLength) && timing.length + epsilon < fullLength
	};
}

/** Reuse the layout through telemetry updates when no authored values changed. */
export function stableList<T>(same: (before: T, after: T) => boolean) {
	let previous: readonly T[] = [];
	return (next: readonly T[]) => {
		if (previous.length !== next.length || next.some((item, index) => !same(previous[index], item)))
			previous = next;
		return previous;
	};
}

export function sameTiming(before: BlockTiming, after: BlockTiming) {
	return (
		before.start === after.start &&
		before.length === after.length &&
		before.offset === after.offset &&
		before.fadeIn === after.fadeIn &&
		before.fadeOut === after.fadeOut
	);
}

/** The visible intervals occupied by two or more clips, with no gaps or duplicate stripes. */
export function overlapRanges(clips: readonly BlockTiming[], view: TimeView): TimeView[] {
	const edges = new Map<number, number>();
	for (const clip of clips) {
		const start = Math.max(view.start, clip.start);
		const end = Math.min(view.end, clip.start + clip.length);
		if (end <= start) continue;
		edges.set(start, (edges.get(start) ?? 0) + 1);
		edges.set(end, (edges.get(end) ?? 0) - 1);
	}
	let count = 0;
	let start = 0;
	const spans = [];
	for (const [time, delta] of [...edges].sort(([a], [b]) => a - b)) {
		const next = count + delta;
		if (count < 2 && next >= 2) start = time;
		// Adding frame-snapped millisecond values can leave a sub-nanosecond seam.
		if (count >= 2 && next < 2 && time - start >= 1e-6) spans.push({ start, end: time });
		count = next;
	}
	return spans;
}
