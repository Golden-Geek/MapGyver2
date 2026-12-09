import type { BlockTiming, TimeView } from 'golden_timeline_ui';

export type FilmTile = { from: number; to: number; sample: number; left: number; width: number };
export type FilmFrame = { time: number; to: number; url: string };
export type FilmMode = 'video' | 'shader' | 'still';

/** One power-of-two grid in source time (Sequence time for shaders). Zooming out
 * selects a subset of the finer grid, and moving a video doesn't move its samples. */
export function filmTiles(timing: BlockTiming, view: TimeView, width: number, mode: FilmMode) {
	const from = Math.max(0, view.start - timing.start);
	const to = Math.min(timing.length, view.end - timing.start);
	if (width <= 0 || to <= from) return [];
	const start = mode === 'video' ? timing.offset : timing.start;
	const capacity = mode === 'shader' ? 8 : 18;
	const target = ((view.end - view.start) * 92) / width;
	const step = Math.max(
		mode === 'shader' ? 512 : 1,
		2 ** Math.round(Math.log2(target)),
		2 ** Math.ceil(Math.log2((to - from) / (capacity - 1)))
	);
	const tiles: FilmTile[] = [];
	for (let edge = Math.floor((start + from) / step) * step; edge < start + to; edge += step) {
		const left = Math.max(start, edge);
		const right = Math.min(start + timing.length, edge + step);
		if (right <= left) continue;
		tiles.push({
			from: left,
			to: right,
			sample: mode === 'still' ? 0 : left,
			left: ((left - start) / timing.length) * 100,
			width: ((right - left) / timing.length) * 100
		});
	}
	return tiles;
}

/** Reuse a finer image inside the new tile, or a coarse image that covered it.
 * Never substitute an image from before the trimmed source range. */
export function filmFrame(
	tile: FilmTile,
	frames: readonly FilmFrame[],
	start: number,
	still: boolean
) {
	if (still) return frames[0];
	let finer: FilmFrame | undefined;
	let coarse: FilmFrame | undefined;
	for (const frame of frames) {
		if (frame.time === tile.sample) return frame;
		if (frame.time >= tile.from && frame.time < tile.to && (!finer || frame.time < finer.time))
			finer = frame;
		if (
			frame.time >= start &&
			frame.time < tile.from &&
			frame.to > tile.from &&
			(!coarse || frame.time > coarse.time)
		)
			coarse = frame;
	}
	return finer ?? coarse;
}
