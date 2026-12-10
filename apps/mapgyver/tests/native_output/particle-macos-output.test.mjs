import assert from 'node:assert/strict';
import test from 'node:test';
import { createMacParticleOutput } from './particle-macos-output.mjs';

function pngHeader(width, height) {
	const bytes = Buffer.from('89504e470d0a1a0a0000000d494844520000000000000000', 'hex');
	bytes.writeUInt32BE(width, 16);
	bytes.writeUInt32BE(height, 20);
	return bytes;
}

const window = (id, width = 640, height = 360) => ({ id, layer: 0, width, height });

test('uses the new Rectangle and preserves the captured pixel extent on Retina and standard screens', async () => {
	for (const { logical, pixel } of [
		{ logical: [320, 180], pixel: [640, 360] },
		{ logical: [640, 360], pixel: [1280, 720] },
		{ logical: [640, 360], pixel: [640, 360] }
	]) {
		const image = pngHeader(...pixel);
		let owned = [window(4)];
		const output = createMacParticleOutput({
			existing: new Set([4]),
			windows: async () => owned,
			capture: async (id) => {
				assert.equal(id, 12);
				return image;
			}
		});
		assert.equal(await output.read(), null);
		owned.push(window(8, 320, 240), window(12, ...logical));
		assert.deepEqual(await output.read(), {
			image,
			extent: { width: pixel[0], height: pixel[1] }
		});
		assert.equal(await output.retired(), false);
		owned = owned.slice(0, -1);
		assert.equal(await output.retired(), true);
	}
});

test('retries a drawable retired mid-capture and surfaces errors for a live drawable', async () => {
	let owned = [window(12)];
	let retire = false;
	const output = createMacParticleOutput({
		existing: new Set(),
		windows: async () => owned,
		capture: async () => {
			if (retire) owned = [];
			throw Error('WindowServer refused capture');
		}
	});
	await assert.rejects(output.read(), /WindowServer refused capture/);
	retire = true;
	assert.equal(await output.read(), null);
	assert(await output.retired());
});

test('rejects duplicate outputs and an image of the wrong aperture or format', async () => {
	let owned = [window(12), window(13)];
	let image = pngHeader(640, 480);
	const output = createMacParticleOutput({
		existing: new Set(),
		windows: async () => owned,
		capture: async () => image
	});
	await assert.rejects(output.read(), /duplicate Screen windows/);
	owned = [window(12)];
	await assert.rejects(output.read(), /different aperture/);
	image = Buffer.alloc(24);
	await assert.rejects(output.read(), /PNG image header/);
});
