// Exercise live Animation folder edits against a high-capacity take through ordinary startup.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdtemp, readFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { directChildren, particleChild } from '../particle-graph.mjs';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-recorder-camera-'));
const host = await openInitialScreenHeadless(directory);
const exec = promisify(execFile);
let token;
async function post(route, body) {
	const response = await fetch(`${host.base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token && { Authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
async function intent(value) {
	const ack = await post('intent', value);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}
const operation = (namespace, operation, payload) =>
	intent({ kind: 'invokeAppOperation', namespace: `mapgyver.${namespace}`, operation, payload });
const inspect = () => operation('recorder', 'inspect', null);
const write = (node, value) =>
	intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
const toggle = (node, enabled) =>
	intent({ kind: 'patchMeta', node: node.node_id, patch: { enabled } });

async function waitFor(accept, timeout = 15000) {
	const deadline = Date.now() + timeout;
	for (;;) {
		const { status } = await inspect();
		assert(status.phase !== 'failed' && Date.now() < deadline, JSON.stringify(status));
		if (accept(status)) return status;
		await delay(40);
	}
}

async function redPositions(video) {
	const width = 320;
	const height = 180;
	const frameBytes = width * height * 3;
	const { stdout: pixels } = await exec(
		process.env.MAPGYVER_RECORDER_FFMPEG ?? 'ffmpeg',
		[
			'-v',
			'error',
			'-i',
			video,
			'-filter_threads',
			'1',
			'-vf',
			`scale=${width}:${height}`,
			'-an',
			'-c:v',
			'rawvideo',
			'-pix_fmt',
			'rgb24',
			'-threads',
			'1',
			'-f',
			'rawvideo',
			'pipe:1'
		],
		{ encoding: 'buffer', maxBuffer: 64 * 1024 * 1024, timeout: 15000, windowsHide: true }
	);
	assert.equal(pixels.length % frameBytes, 0);
	const positions = [];
	for (let offset = 0; offset < pixels.length; offset += frameBytes) {
		let count = 0;
		let sum = 0;
		for (let index = 0; index < frameBytes; index += 3) {
			const [r, g, b] = [
				pixels[offset + index],
				pixels[offset + index + 1],
				pixels[offset + index + 2]
			];
			if (r < 90 || r < Math.max(g, b) + 60) continue;
			count++;
			sum += (index / 3) % width;
		}
		positions.push(count > 3 ? sum / count : null);
	}
	return positions;
}

try {
	token = (await post('session', {})).token;
	const project = path.join(directory, 'camera.mapgyver');
	const { reference } = await operation('media', 'edit', {
		kind: 'CreateMedia',
		media_kind: 'ParticleSystem',
		label: 'Recorded Particles'
	});
	const { recorder } = await inspect();
	const take = (kind, extra) => operation('recorder', 'edit', { kind, recorder, ...extra });
	await take('addTrack', { source: reference.media });
	const { nodes } = await post('snapshot', { scope: 'wholeGraph' });
	const node = (uuid) => nodes.find((entry) => entry.uuid === uuid);
	const child = (owner, key) => {
		const entry = particleChild(nodes, owner, key);
		assert(entry, `Missing ${key} on ${owner.meta.label}`);
		return entry;
	};
	const set = (owner, key, value) => write(child(owner, key), value);
	const scene = child(node(reference.media), 'particle_scene');
	const particles = child(scene, 'particles');
	const emitter = child(scene, 'emitter');
	const camera = child(scene, 'camera');
	const animation = directChildren(nodes, camera).find((entry) => entry.decl_id === 'animation');
	assert(animation?.meta.can_be_disabled);
	await set(particles, 'capacity', { Int: 2_000_000 });
	await set(particles, 'paused', { Bool: true });
	await set(particles, 'point_size', { Float: 96 });
	await set(particles, 'fade', { Float: 0 });
	await set(emitter, 'position', { Vec3: [2, 0, 0] });
	await set(emitter, 'speed', { Float: 0 });
	await set(emitter, 'rate', { Float: 1 });
	await set(emitter, 'lifetime', { Float: 1 });
	await set(emitter, 'birth_color', { Color: [1, 0, 0, 1] });
	await set(camera, 'pan_speed', { Float: 95 });
	await set(camera, 'animation_fade_time', { Float: 0.1 });
	await toggle(animation, false);
	await set(node(recorder), 'fps', { Int: 24 });
	assert.equal((await post('project-save', { path: project })).ok, true);
	await take('start');
	await waitFor(({ phase, frames }) => phase === 'recording' && frames >= 8);
	const transitions = [];
	for (const [index, enabled] of [true, false, true, false].entries()) {
		if (index === 2) {
			// With births off, a rebuilt rather than retained pool would be visibly empty.
			await set(emitter, 'rate', { Float: 0 });
		}
		const first = (await inspect()).status.frames;
		await toggle(animation, enabled);
		const recording = await waitFor(
			({ phase, frames }) => phase === 'recording' && frames >= first + 12
		);
		transitions.push({ enabled, first, last: recording.frames });
	}
	await take('stop');
	const saved = await waitFor(({ phase }) => phase === 'saved');
	const manifest = JSON.parse(await readFile(path.join(saved.folder, 'take.json'), 'utf8'));
	const video = path.join(saved.folder, manifest.tracks[0].file);
	const probe = JSON.parse(
		(
			await exec(
				'ffprobe',
				['-v', 'error', '-count_frames', '-show_streams', '-of', 'json', video],
				{ timeout: 15000, windowsHide: true }
			)
		).stdout
	).streams[0];
	assert.equal(Number(probe.nb_read_frames), saved.frames);
	const positions = await redPositions(video);
	assert.equal(positions.length, saved.frames);
	const resting = positions[3];
	assert(resting !== null, 'The paused scene starts with a visible particle');
	for (const { enabled, first, last } of transitions) {
		const tail = positions.slice(Math.max(first, last - 4), last).filter((x) => x !== null);
		assert(
			tail.length,
			`No visible particle after Animation was ${enabled ? 'enabled' : 'disabled'}`
		);
		assert(
			tail.some((x) => (enabled ? Math.abs(x - resting) > 3 : Math.abs(x - resting) < 2)),
			`Animation ${enabled}, resting position ${resting}, observed positions ${tail}`
		);
	}
	console.log(
		JSON.stringify({ result: 'pass', frames: saved.frames, repeats: saved.repeatedFrames, video })
	);
} catch (error) {
	console.error(host.log());
	throw error;
} finally {
	await host.close();
}
