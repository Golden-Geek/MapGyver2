import { length, scale, type V3 } from './geometry';

export interface PatternNoise {
	sphere: boolean;
	halfExtent: V3;
	seed: number;
}

// Keep the seeded, periodic gradient noise in step with the particle procedure.
function random(seed: number) {
	seed ^= seed >>> 16;
	seed = Math.imul(seed, 0x7feb352d);
	seed ^= seed >>> 15;
	seed = Math.imul(seed, 0x846ca68b);
	seed ^= seed >>> 16;
	return (seed & 0x00ffffff) / 16777216;
}

export function noiseOffset(noise: PatternNoise, time: number, member: number): V3 {
	const origin = time - Math.floor(time);
	const sample = (axis: number) => {
		const salt = noise.seed + member * 31337 + axis * 2719;
		const phase = origin + random(salt);
		const cycle = (phase - Math.floor(phase)) * 8;
		const cell = Math.floor(cycle);
		const t = cycle - cell;
		const gradient = (at: number) => (random(salt + 1 + (at % 8) * 137) >= 0.5 ? 1 : -1);
		const fade = t * t * t * (t * (t * 6 - 15) + 10);
		const a = t * gradient(cell);
		const b = (t - 1) * gradient(cell + 1);
		return Math.max(-1, Math.min(1, 2 * (a + (b - a) * fade)));
	};
	let point: V3 = [sample(0), sample(1), sample(2)];
	if (noise.sphere) point = scale(point, 1 / Math.max(1, length(point)));
	return [
		point[0] * noise.halfExtent[0],
		point[1] * noise.halfExtent[1],
		point[2] * noise.halfExtent[2]
	];
}
