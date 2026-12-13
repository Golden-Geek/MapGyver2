// Record the already-running Slime field. A second renderer would start from the seed.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdtemp, readFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import {
	child,
	installExtensionArchive,
	mediaExtensionHost,
	mediaExtensionSettings
} from '../browser/media-extension-host.mjs';
import { openInitialScreenDesktop, openInitialScreenHeadless } from './initial-screen-host.mjs';

const archive = process.env.MAPGYVER_TEST_SLIME_PACKAGE;
assert(archive && process.env.MAPGYVER_TEST_BINARY, 'Set the archive and executable paths');
const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-recorder-slime-'));
await installExtensionArchive(directory, archive);
const desktop = process.argv.includes('--desktop');
const native = desktop && process.platform === 'win32';
const host = desktop
	? await openInitialScreenDesktop(directory)
	: await openInitialScreenHeadless(directory, { frontend: true });
const { authenticate, request, post, intent, edit, graph, wait } = mediaExtensionHost(host);
const ffmpeg = process.env.MAPGYVER_RECORDER_FFMPEG ?? 'ffmpeg';
const execute = promisify(execFile);

async function decode(file, input) {
	const pending = execute(
		ffmpeg,
		[
			'-v',
			'error',
			'-i',
			file,
			'-filter_threads',
			'1',
			'-vf',
			'scale=256:144',
			'-frames:v',
			'1',
			'-an',
			'-pix_fmt',
			'rgb24',
			'-threads',
			'1',
			'-f',
			'rawvideo',
			'pipe:1'
		],
		{ timeout: 5000, encoding: 'buffer', windowsHide: true }
	);
	if (input) pending.child.stdin.end(input);
	const { stdout } = await pending;
	assert.equal(stdout.length, 256 * 144 * 3);
	return stdout;
}

function difference(left, right) {
	let total = 0;
	for (let index = 0; index < left.length; index++) total += Math.abs(left[index] - right[index]);
	return total / left.length;
}

try {
	await authenticate();
	const extent = { width: 512, height: 288 };
	const { reference } = await edit({
		kind: 'CreateMediaByType',
		media_type: 'mapgyver.media.extension:mapgyver.examples.slime:slime',
		label: 'Recording Slime'
	});
	const screenEdit = (payload) => edit(payload, 'mapgyver.screens');
	const {
		snapshot: {
			screens: [screen]
		}
	} = await screenEdit({ kind: 'InspectManager' });
	await screenEdit({
		kind: 'ConfigureScreen',
		screen: screen.id,
		definition: {
			...screen.definition,
			enabled: true,
			target:
				desktop && !native
					? { kind: 'Rectangle', bounds: { left: 16, top: 16, extent } }
					: { kind: 'Spout', sender: 'Shared Slime Recorder fixture', extent }
		}
	});
	const [surface] = screen.surfaces;
	await screenEdit({
		kind: 'ConfigureSurface',
		reference: surface.reference,
		definition: { ...surface.definition, source: reference, calibration: 'Off' }
	});
	const previewSource = JSON.stringify({ kind: 'Screen', screen: screen.id });
	async function preview() {
		const response = await request('browser-preview', {
			source: previewSource,
			quality: 'high',
			refresh: true
		});
		return response.status === 200 ? Buffer.from(await response.arrayBuffer()) : null;
	}
	const inspect = () =>
		intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.recorder',
			operation: 'inspect',
			payload: null
		});
	const { recorder } = await inspect();
	const nodes = await graph();
	const media = nodes.find((node) => node.uuid === reference.media);
	const settings = mediaExtensionSettings(nodes, media);
	const simulation = child(nodes, settings, 'simulation');
	const pause = child(nodes, simulation, 'simulation/paused');
	const recorderNode = nodes.find((node) => node.uuid === recorder);
	function parameter(owner, name) {
		for (const id of owner.children ?? []) {
			const node = nodes.find((node) => node.node_id === id);
			if (node.decl_id.split('/').at(-1) === name) return node;
		}
		for (const id of owner.children ?? []) {
			const value = parameter(
				nodes.find((node) => node.node_id === id),
				name
			);
			if (value) return value;
		}
	}
	const write = (node, value) =>
		intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
	const setting = (name, value) => write(parameter(recorderNode, name), value);
	const take = (kind, options) => edit({ kind, recorder, ...options }, 'mapgyver.recorder');
	await write(pause, { Bool: true });
	const seeded = await decode('pipe:0', await wait(preview, Boolean, 'Paused seed Screen'));
	if (desktop && process.env.XWININFO) {
		const windows = async () => (await execute(process.env.XWININFO, ['-root', '-tree'])).stdout;
		await wait(windows, (tree) => tree.includes('MapGyver Screen Output'), 'Desktop Screen window');
	}
	if (native) {
		// Expire the seed readback, then advance only the mapped Spout Screen. The
		// first Browser Preview frame after pausing must show that advanced state.
		await delay(2700);
		await write(pause, { Bool: false });
		await delay(700);
		await write(pause, { Bool: true });
		const advanced = await decode(
			'pipe:0',
			await wait(preview, Boolean, 'First native Screen readback')
		);
		assert(difference(advanced, seeded) > 2, 'Joining Preview keeps the native Screen simulation');
	}
	await write(pause, { Bool: false });
	await wait(
		async () => {
			const jpeg = await preview();
			return jpeg && difference(await decode('pipe:0', jpeg), seeded);
		},
		(delta) => delta > 2,
		'Slime advanced beyond its seed'
	);
	await write(pause, { Bool: true });
	let previous;
	let repeats = 0;
	const frozenJpeg = await wait(
		async () => {
			const frame = await preview();
			repeats = frame && previous?.equals(frame) ? repeats + 1 : 0;
			previous = frame;
			return repeats >= 4 ? frame : null;
		},
		Boolean,
		'Advanced Slime is frozen'
	);
	const frozen = await decode('pipe:0', frozenJpeg);
	assert(difference(frozen, seeded) > 2);

	if (!process.argv.includes('--preview-only')) {
		await take('addTrack', { source: screen.id });
		await take('addTrack', { source: reference.media });
		await setting('fps', { Int: 24 });
		await setting('extent', { Vec2: [320, 180] });
		assert.equal(
			(await post('project-save', { path: path.join(directory, 'slime.mapgyver') })).ok,
			true
		);
		const phase = async () => {
			await preview();
			const { status } = await inspect();
			assert.notEqual(status.phase, 'failed', JSON.stringify(status) + host.log());
			return status;
		};
		async function record(resolution) {
			await take('start');
			await wait(
				phase,
				({ phase, frames }) => phase === 'recording' && frames >= 8,
				'Live Screen take'
			);
			await take('stop');
			const ended = await wait(phase, ({ phase }) => phase === 'saved', 'Finalized take');
			const manifest = JSON.parse(await readFile(path.join(ended.folder, 'take.json'), 'utf8'));
			assert.deepEqual(manifest.resolution, resolution);
			assert.equal(manifest.tracks.length, 2);
			const videos = await Promise.all(
				manifest.tracks.map((track) => decode(path.join(ended.folder, track.file)))
			);
			assert(
				difference(videos[0], videos[1]) < 0.5,
				'Screen and direct media share the paused simulation'
			);
			return { video: videos[0], frames: manifest.frameCount };
		}
		const { video, frames } = await record([320, 180]);
		const fromFrozen = difference(video, frozen);
		const fromSeed = difference(video, seeded);
		assert(fromFrozen + 1 < fromSeed, JSON.stringify({ fromFrozen, fromSeed }));
		await delay(80);
		const after = await decode(
			'pipe:0',
			await wait(preview, Boolean, 'Screen after Recorder detached')
		);
		assert(difference(after, frozen) < 0.5);
		await setting('extent', { Vec2: [256, 144] });
		await setting('reset_time', { Bool: true });
		const reset = await record([256, 144]);
		const resetScreen = await decode(
			'pipe:0',
			await wait(preview, Boolean, 'Screen after Recorder reset')
		);
		assert(difference(resetScreen, seeded) < 0.5);
		const resetFromSeed = difference(reset.video, seeded);
		const resetFromFrozen = difference(reset.video, frozen);
		assert(resetFromSeed + 1 < resetFromFrozen, JSON.stringify({ resetFromSeed, resetFromFrozen }));
		console.log(JSON.stringify({ fromFrozen, fromSeed, frames, afterResetFrames: reset.frames }));
	} else {
		console.log(JSON.stringify({ previewFromSeed: difference(frozen, seeded) }));
	}
} finally {
	await host.close();
}
