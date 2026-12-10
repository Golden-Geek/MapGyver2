import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const run = promisify(execFile);
const bounds = { left: 96, top: 120, extent: { width: 640, height: 360 } };
const ratio = bounds.extent.width / bounds.extent.height;
const pngSignature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);

function pngExtent(image) {
	assert(
		image.length >= 24 &&
			image.subarray(0, 8).equals(pngSignature) &&
			image.readUInt32BE(8) === 13 &&
			image.toString('ascii', 12, 16) === 'IHDR',
		'WindowServer capture must have a PNG image header'
	);
	const width = image.readUInt32BE(16);
	const height = image.readUInt32BE(20);
	assert(width > 0 && height > 0 && width * height * 3 <= 8 * 1024 * 1024);
	assert(Math.abs(width / height - ratio) < 0.02, 'WindowServer captured a different aperture');
	return { width, height };
}

export function createMacParticleOutput({ windows, existing, capture }) {
	async function output() {
		const candidates = (await windows()).filter(
			// Cocoa reports logical size. Allow 1× and 2× backing scales, and rounding at the edges.
			({ id, layer, width, height }) =>
				!existing.has(id) &&
				layer >= 0 &&
				width >= bounds.extent.width / 2 - 2 &&
				width <= bounds.extent.width + 2 &&
				Math.abs(width / height - ratio) < 0.02
		);
		assert(candidates.length < 2, 'The app created duplicate Screen windows');
		return candidates[0];
	}
	return {
		target: { kind: 'Rectangle', bounds },
		async read() {
			const window = await output();
			if (!window) return null;
			let image;
			try {
				image = await capture(window.id);
			} catch (error) {
				// A document replacement can retire the drawable between discovery and capture.
				// Still surface capture errors for any window that the server reports as live.
				if (!(await windows()).some(({ id }) => id === window.id)) return null;
				throw error;
			}
			return { image, extent: pngExtent(image) };
		},
		async retired() {
			return (await output()) === undefined;
		}
	};
}

export async function openMacParticleOutput({ pid, directory }) {
	assert.equal(process.platform, 'darwin');
	const observer = path.join(directory, 'macos-windows');
	const source = fileURLToPath(new URL('./macos_windows.swift', import.meta.url));
	await run('swiftc', ['-swift-version', '5', source, '-o', observer], { timeout: 60000 });
	const windows = async () => {
		const { stdout } = await run(observer, [String(pid)], { timeout: 4000 });
		return JSON.parse(stdout);
	};
	const deadline = Date.now() + 12000;
	for (;;) {
		const visible = await windows();
		if (visible.some(({ layer, height }) => layer === 0 && height >= 100)) {
			const picture = path.join(directory, 'macos-particle-output.png');
			return createMacParticleOutput({
				windows,
				existing: new Set(visible.map(({ id }) => id)),
				async capture(id) {
					await run(
						'/usr/sbin/screencapture',
						['-x', '-o', '-t', 'png', '-l', String(id), picture],
						{
							timeout: 4000
						}
					);
					return readFile(picture);
				}
			});
		}
		assert(Date.now() < deadline, 'WindowServer did not observe the workbench window');
		await delay(80);
	}
}
