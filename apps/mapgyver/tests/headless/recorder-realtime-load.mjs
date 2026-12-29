import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

assert(process.argv[2], 'Pass a temporary project directory.');
const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const resolution = Number(process.env.MAPGYVER_RECORDER_LOAD_WIDTH ?? 3840);
const extent = { width: resolution, height: (resolution * 9) / 16 };
const fps = Number(process.env.MAPGYVER_RECORDER_LOAD_FPS ?? 60);
const ffprobe = promisify(execFile);
const host = await openInitialScreenHeadless(directory, {
	environment: {
		MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1',
		MAPGYVER_NATIVE_DIAGNOSTICS: path.join(directory, 'traces')
	}
});
let token;
async function post(route, body) {
	const response = await fetch(host.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: 'Bearer ' + token })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
async function send(intent) {
	const ack = await post('intent', intent);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}
function operation(namespace, operation, payload) {
	return send({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.' + namespace,
		operation,
		payload
	});
}
const inspect = () => operation('recorder', 'inspect', null);
async function phase(wanted, timeout = 30000) {
	const until = Date.now() + timeout;
	for (;;) {
		const { status } = await inspect();
		if (status.phase === wanted) return status;
		assert(status.phase !== 'failed' && Date.now() < until, JSON.stringify(status));
		await delay(40);
	}
}

try {
	token = (await post('session', {})).token;
	const { recorder } = await inspect();
	const edit = (kind, fields) => operation('recorder', 'edit', { kind, recorder, ...fields });
	const media = (payload) => operation('media', 'edit', payload);
	const { reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'ParticleSystem',
		label: 'Recording load'
	});
	await media({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent }
	});
	const screen = (payload) => operation('screens', 'edit', payload);
	const target = (await screen({ kind: 'InspectManager' })).snapshot.screens[0];
	const surface = target.surfaces[0];
	await screen({
		kind: 'ConfigureSurface',
		reference: surface.reference,
		definition: { ...surface.definition, source: reference }
	});
	await edit('addTrack', { source: reference.media });
	await edit('addTrack', { source: target.id });
	const nodes = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const byId = new Map(nodes.map((node) => [node.node_id, node]));
	function param(owner, key) {
		for (const id of owner.children ?? []) {
			const node = byId.get(id);
			if (node.decl_id.split('/').at(-1) === key) return node;
			if (node.node_type === 'folder') {
				const nested = param(node, key);
				if (nested) return nested;
			}
		}
	}
	const settings = nodes.find((row) => row.uuid === recorder);
	const set = (owner, key, value) =>
		send({ kind: 'setParam', node: param(owner, key).node_id, value, behaviour: 'Append' });
	await set(settings, 'extent', { Vec2: [extent.width, extent.height] });
	await set(settings, 'fps', { Int: fps });
	await set(settings, 'codec', { Enum: 'H.265' });
	const particles = nodes.find((row) => row.node_type === 'mapgyver.particle.particles');
	assert(particles);
	await set(particles, 'capacity', { Int: 60000 });
	await set(particles, 'point_size', { Float: 13 });
	const emitter = nodes.find((row) => row.node_type === 'mapgyver.particle.emitter');
	await set(emitter, 'rate', { Float: 18000 });
	await post('project-save', { path: path.join(directory, 'recorder-load.mapgyver') });
	await edit('start');
	await phase('recording');
	const loadMs = Number(process.env.MAPGYVER_RECORDER_LOAD_MS ?? 6000);
	await delay(loadMs);
	await edit('stop');
	const saved = await phase('saved');
	const manifest = JSON.parse(await readFile(path.join(saved.folder, 'take.json'), 'utf8'));
	assert.equal(manifest.tracks.length, 2);
	assert(manifest.frameCount >= Math.floor((loadMs * fps) / 1000));
	assert.equal(manifest.frameTimeline.incomplete, false);
	const history = [0, 1].map((track) =>
		manifest.frameTimeline.spans
			.filter((span) => span.track === track)
			.map(({ track, ...frame }) => frame)
	);
	assert.deepEqual(
		history[0],
		history[1],
		'each track encodes the same frame set at the same time'
	);
	let offset = 0,
		repeatedRun = 0,
		maxRepeatedRun = 0,
		distinctReadbacks = 0;
	for (const { firstFrame, copies, repeated } of history[0]) {
		assert.equal(firstFrame, offset);
		offset += copies;
		if (repeated) {
			repeatedRun += copies;
			maxRepeatedRun = Math.max(maxRepeatedRun, repeatedRun);
		} else {
			distinctReadbacks++;
			repeatedRun = 0;
		}
	}
	assert.equal(offset, manifest.frameCount);
	const tailRepeat = repeatedRun;
	const streams = [];
	for (const { file } of manifest.tracks) {
		const { stdout } = await ffprobe(
			'ffprobe',
			[
				'-v',
				'error',
				'-select_streams',
				'v:0',
				'-show_entries',
				'stream=r_frame_rate,width,height,duration:frame=best_effort_timestamp_time',
				'-of',
				'json',
				path.join(saved.folder, file)
			],
			{ timeout: 45000, windowsHide: true }
		);
		const {
			streams: [stream],
			frames
		} = JSON.parse(stdout);
		assert.equal(frames.length, manifest.frameCount);
		for (const [index, frame] of frames.entries()) {
			assert(Math.abs(Number(frame.best_effort_timestamp_time) - index / fps) < 0.000002);
		}
		assert.equal(stream.r_frame_rate, fps + '/1');
		assert.equal(stream.width, extent.width);
		assert.equal(stream.height, extent.height);
		assert(Math.abs(Number(stream.duration) - manifest.frameCount / fps) < 1 / fps);
		streams.push({ file, frames: frames.length, duration: stream.duration });
	}
	const { frameTimeline, ...take } = manifest;
	console.log(
		JSON.stringify({ take, distinctReadbacks, maxRepeatedRun, tailRepeat, streams }, null, 2)
	);
	if (!process.argv.includes('--measure-only')) {
		assert(
			tailRepeat < fps / 2,
			'finalization must not replace the end of the take with a long held frame'
		);
		assert(maxRepeatedRun < fps, 'an overloaded take should still show motion throughout');
	}
} catch (error) {
	throw new Error(host.log(), { cause: error });
} finally {
	await host.close();
}
