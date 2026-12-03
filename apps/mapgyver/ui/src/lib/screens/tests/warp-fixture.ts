import type { SurfaceSnapshot } from '../generated/SurfaceSnapshot';

export function noInnerWarp(): Pick<SurfaceSnapshot, 'inner_warp' | 'warp_guides'> {
	return {
		inner_warp: {
			mode: 'Off',
			grid: { x: 2, y: 2, offsets: Array.from({ length: 9 }, () => ({ x: 0, y: 0 })) },
			custom_points: []
		},
		warp_guides: { corners_valid: true, handles: [], lines: [], outline: [] }
	};
}
