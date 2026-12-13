// Exercise the installed encoder with the Recorder's input formats and muxers.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';

const [command, ...prefix] = process.argv.slice(2);
assert(command && path.isAbsolute(command), 'Pass the installed FFmpeg executable by absolute path');
const directory = mkdtempSync(path.join(tmpdir(), 'mapgyver-recorder-codecs-'));
const env = process.platform === 'win32'
	? { SystemRoot: process.env.SystemRoot, PATH: path.join(process.env.SystemRoot, 'System32') }
	: { PATH: directory };
function ffmpeg(args, input) {
	const result = spawnSync(command, [...prefix, '-hide_banner', '-loglevel', 'error', '-nostdin', ...args], {
		cwd: directory, env, input, encoding: 'utf8', windowsHide: true, timeout: 30000
	});
	assert.ifError(result.error);
	assert.equal(result.status, 0, result.stderr);
}

try {
	ffmpeg(['-f', 's16le', '-ar', '48000', '-ac', '1', '-i', 'pipe:0', '-c:a', 'pcm_s16le', 'Audio.wav'],
		Buffer.alloc(8000));
	const formats = [
		['libx264', 'mp4', 'aac', ['-preset', 'ultrafast', '-pix_fmt', 'yuv420p'], 'avc1'],
		['libx265', 'mp4', 'aac', ['-preset', 'ultrafast', '-x265-params', 'pools=2:frame-threads=2:log-level=error',
			'-pix_fmt', 'yuv420p', '-tag:v', 'hvc1'], 'hvc1'],
		['prores_ks', 'mov', 'pcm_s16le', ['-profile:v', '2', '-pix_fmt', 'yuv422p10le'], 'apcn'],
		['hap', 'mov', 'pcm_s16le', ['-format', 'hap'], 'Hap1']
	];
	const pixels = Buffer.alloc(160 * 96 * 4 * 3);
	for (const [codec, container, audio, options, fourcc] of formats) {
		const video = `${codec}.${container}`;
		const mixed = `${codec}-audio.${container}`;
		ffmpeg([
			'-filter_threads', '1', '-f', 'rawvideo', '-pixel_format', 'bgra', '-video_size', '160x96',
			'-framerate', '24', '-i', 'pipe:0', '-an', '-c:v', codec, '-threads', '4',
			...options, '-f', container, video
		], pixels);
		ffmpeg(['-i', video, '-i', 'Audio.wav', '-map', '0:v:0', '-map', '1:a:0',
			'-c:v', 'copy', '-c:a', audio, mixed]);
		const file = readFileSync(path.join(directory, mixed));
		assert(file.includes('moov') && file.includes(fourcc) && file.includes('soun'), mixed);
	}
	console.log('Packaged H.264, H.265, ProRes and Hap encoding with AAC and PCM passed.');
} finally {
	rmSync(directory, { recursive: true, force: true });
}
