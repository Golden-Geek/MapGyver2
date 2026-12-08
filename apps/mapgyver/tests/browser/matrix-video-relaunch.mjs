import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { observeNativeAdapter } from './native-adapter.mjs';
import { openNativeEditor } from './native-editor.mjs';

const directory = path.resolve(process.argv[2] ?? `target/matrix-video-relaunch-${Date.now()}`);
await mkdir(directory, { recursive: true });
const execute = promisify(execFile);
const run = async (file, args) =>
	(await execute(file, args, { windowsHide: true, timeout: 15000 })).stdout;
const file = process.argv[3] ?? path.join(directory, 'pattern.mp4');
if (!process.argv[3]) {
	await run('ffmpeg', [
		'-v',
		'error',
		'-y',
		'-f',
		'lavfi',
		'-i',
		'testsrc2=s=1920x1080:r=24:d=8',
		'-vf',
		'eq=brightness=0.16',
		'-c:v',
		'libx264',
		'-threads',
		'4',
		'-preset',
		'fast',
		'-profile:v',
		'main',
		'-pix_fmt',
		'yuv420p',
		file
	]);
}
const observer = path.resolve('target/debug/native_qualification.exe');
const hardware = JSON.parse(await run(observer, ['--role', 'hardware']));
const native = await openNativeEditor();
let token,
	ordinal = 0;
async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
async function edit(payload, namespace = 'media') {
	const ack = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${namespace}`,
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}
async function wait(read, accept, detail) {
	const deadline = Date.now() + 4500;
	for (;;) {
		const value = await read();
		if (accept(value)) return value;
		assert(Date.now() < deadline, `${detail}: ${JSON.stringify(value)}`);
		await delay(30);
	}
}
try {
	token = (await post('/api/ui/session', {})).token;
	await native.page.waitForURL(`${native.base}/**`);
	const sender = `MapGyver-Video-Matrix-Relaunch-${randomUUID()}`;
	const extent = { width: 160, height: 120 };
	const create = async (kind) =>
		(await edit({ kind: 'CreateMedia', media_kind: kind, label: `Relaunch ${kind}` })).reference;
	const owner = await create('Matrix');
	const matrix = (operation) => edit({ kind: 'Matrix', media: owner.media, edit: operation });
	await edit({
		kind: 'ConfigureMediaResolution',
		media: owner.media,
		size: { kind: 'Fixed', extent }
	});
	const {
		items: [group]
	} = await matrix({ kind: 'AddGroup', parent: null, label: 'Relaunch group' });
	await matrix({ kind: 'ConfigureItem', item: group, settings: { expose_channel: true } });
	const {
		items: [row]
	} = await matrix({ kind: 'AddLayers', parent: group.id, count: 1 });
	const layer = row.id;
	const { group: columns } = await matrix({
		kind: 'AddColumnGroup',
		parent: null,
		label: 'Relaunch columns'
	});
	const { columns: added } = await matrix({ kind: 'AddColumns', parent: columns, count: 2 });
	const [active, empty] = (await matrix({ kind: 'Inspect' })).snapshot.columns.filter(({ id }) =>
		added.includes(id)
	);
	const { media } = await matrix({
		kind: 'DropFile',
		target: { kind: 'Cell', layer, column: active.id },
		path: file
	});
	const source = (await edit({ kind: 'InspectChannels', query: { media, start: 0, count: 1 } }))
		.page.channels[0].reference;
	await matrix({
		kind: 'ConfigureLayer',
		layer,
		settings: { size: extent, position: [0, 0], duration_ms: 0 }
	});
	await matrix({
		kind: 'ConfigureCell',
		layer,
		column: active.id,
		settings: { size: extent, position: [0, 0], fit_mode: 'Stretch', opacity: 1, enabled: true }
	});
	const { screen, surface } = await edit(
		{ kind: 'CreateScreen', label: 'Relaunch output' },
		'screens'
	);
	const { snapshot } = await edit({ kind: 'InspectSurface', reference: surface }, 'screens');
	const { channel: output } = (await matrix({ kind: 'Inspect' })).snapshot.items.find(
		({ id }) => id.id === group.id
	);
	await edit(
		{
			kind: 'ConfigureSurface',
			reference: surface,
			definition: { ...snapshot.definition, source: output }
		},
		'screens'
	);
	await edit(
		{
			kind: 'ConfigureScreen',
			screen,
			definition: { enabled: true, target: { kind: 'Spout', sender, extent } }
		},
		'screens'
	);
	const adapter = await observeNativeAdapter(native.page, hardware);
	const playback = async () => (await matrix({ kind: 'InspectPlayback' })).snapshot;
	const video = async () => (await edit({ kind: 'InspectVideo', media: source.media })).snapshot;
	async function launch(column, mode) {
		const before = await playback();
		await matrix({ kind: 'LaunchColumn', column, mode });
		await wait(
			playback,
			({ desired_column, launch_id }) =>
				desired_column === column && launch_id !== before.launch_id,
			'committed launch'
		);
	}
	async function sample() {
		const folder = path.join(directory, `capture-${++ordinal}`);
		await run(observer, [
			'--role',
			'video-pixels',
			'--adapter',
			String(adapter.index),
			'--name',
			sender,
			'--directory',
			folder
		]);
		const { rgba } = JSON.parse(
			await run('python', [
				'apps/mapgyver/tests/native/video_policy_pixels.py',
				path.join(folder, 'pixels.png')
			])
		);
		return {
			rgba,
			transport: await video(),
			source: (await edit({ kind: 'InspectVideoSource', reference: source })).status,
			frame: (await edit({ kind: 'InspectVideoFrame', reference: source })).frame
		};
	}
	const lit = ({ rgba }) => rgba.some((pixel) => Math.max(...pixel.slice(0, 3)) > 40);
	const playingAtFullOpacity = (sample) =>
		lit(sample) && sample.rgba.every((pixel) => pixel[3] >= 250) && sample.transport.playing;
	await matrix({
		kind: 'ConfigureColumn',
		column: active.id,
		definition: { transition: { duration_ms: 300, curve: 'Linear' } }
	});
	for (const mode of ['Cut', 'Configured']) {
		await launch(empty.id, 'Cut');
		await wait(sample, (value) => !lit(value), 'empty column must clear the output');
		await launch(active.id, mode);
		await wait(sample, playingAtFullOpacity, `${mode} initial launch must render the Video`);
		for (let cycle = 0; cycle < 5; cycle++) {
			await launch(active.id, mode);
			const started = await wait(
				video,
				({ position_ms, playing }) => playing && position_ms > 350,
				`${mode} relaunch ${cycle + 1} advances through the transition`
			);
			const visible = await wait(
				sample,
				playingAtFullOpacity,
				`${mode} relaunch ${cycle + 1} must be visible while Playing`
			);
			assert(visible.transport.position_ms > started.position_ms);
			assert(
				playingAtFullOpacity(await sample()),
				`${mode} relaunch ${cycle + 1} must stay visible`
			);
		}
	}
	console.log(
		'Matrix Video stays visible across Cut and configured relaunches through an exposed Group'
	);
} finally {
	await native.close();
}
