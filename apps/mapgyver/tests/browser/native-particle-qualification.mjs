// Reopen shipped and historical projects on the pinned D3D11 renderer, then measure steady native work.
import assert from 'node:assert/strict';
import { particleChild } from '../particle-graph.mjs';
import { execFileSync } from 'node:child_process';
import { randomUUID, createHash } from 'node:crypto';
import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { release } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { adapterKey, observeNativeAdapter } from './native-adapter.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { traceRows } from './native-particle-lifecycle.mjs';
import { analyzeParticleQualification, poolBytes } from './particle-qualification-analysis.mjs';

const root = path.resolve(process.argv[2] ?? 'target/mapgyver-particle-qualification');
const bundledExample = path.resolve('apps/mapgyver/examples/particle-spirals.mapgyver');
const example = path.resolve(process.env.MAPGYVER_PARTICLE_EXAMPLE ?? bundledExample);
const legacy = path.resolve('apps/mapgyver/tests/fixtures/particle-phase3.mapgyver');
const app = path.resolve(process.env.MAPGYVER_TEST_BINARY ?? 'target/debug/MapGyver.exe');
const executable = path.resolve(
	process.env.MAPGYVER_NATIVE_QUALIFICATION_BINARY ?? 'target/debug/native_qualification.exe'
);
const args = { windowsHide: true, encoding: 'utf8', timeout: 15000 };
const run = (binary, values) => execFileSync(binary, values, args);
const hash = async (file) =>
	createHash('sha256')
		.update(await readFile(file))
		.digest('hex');
const exampleHash = await hash(example);
if (example !== bundledExample) {
	assert.equal(
		exampleHash,
		await hash(bundledExample),
		'Installed Particle Spirals differs from the checked-in project'
	);
}
const sha256 = {
	example: exampleHash,
	historical: await hash(legacy),
	app: await hash(app),
	receiver: await hash(executable)
};
const hardware = JSON.parse(run(executable, ['--role', 'hardware']));
const adapters = hardware.adapters.filter((adapter) => !adapter.software);
const scope = 'mapgyver.particle.';
const settleMs = 1800;
const sampleMs = 5000;
const extents = [
	{ width: 1920, height: 1080 },
	{ width: 3840, height: 2160 }
];
const counts = [768, 16384, 65536];
const smokeExtent = { width: 640, height: 360 };

async function until(label, observe, condition, timeout = 12000) {
	const deadline = Date.now() + timeout;
	for (;;) {
		const value = await observe();
		if (condition(value)) return value;
		assert(Date.now() < deadline, `${label} did not become ready`);
		await delay(100);
	}
}

function uniquePools(logs) {
	const pools = new Map();
	for (const { event } of logs.flat()) {
		const row = event?.ProcedureStorage;
		if (!row) continue;
		if (row.allocated) {
			assert(!pools.has(row.storage));
			pools.set(row.storage, { bytes: row.bytes, released: false });
		} else {
			const pool = pools.get(row.storage);
			assert(pool && !pool.released && pool.bytes === row.bytes);
			pool.released = true;
		}
	}
	return pools;
}

const paramTypes = {
	particles: {
		capacity: 'Int',
		paused: 'Bool',
		reset: 'Trigger',
		point_size: 'Float',
		color_override: 'Color',
		gradient_max_speed: 'Float',
		appearance: 'Enum',
		fade: 'Float'
	},
	emitter: {
		active: 'Bool',
		shape: 'Enum',
		position: 'Vec3',
		rotation: 'Vec3',
		extent: 'Vec3',
		rate: 'Float',
		lifetime: 'Float',
		speed: 'Float',
		spread: 'Float',
		group: 'Enum',
		birth_color: 'Color'
	},
	camera: {
		position: 'Vec3',
		rotation: 'Vec3',
		projection: 'Enum',
		field_of_view: 'Float',
		view_height: 'Float'
	},
	directional_force: { rotation: 'Vec3', strength: 'Float', target: 'Enum' },
	vortex: {
		position: 'Vec3',
		rotation: 'Vec3',
		radius: 'Float',
		strength: 'Float',
		target: 'Enum'
	},
	behavior_definition: { hook: 'Enum', source: 'Str' },
	behavior_instance: { definition: 'Reference', target: 'Enum' }
};

async function qualify(hardwareIndex) {
	const adapterEntry = adapters[hardwareIndex];
	const adapterIndex = hardware.adapters.indexOf(adapterEntry);
	const directory = await mkdtemp(path.join(root, `gpu-${hardwareIndex}-`));
	const traces = path.join(directory, 'traces');
	const profile = path.join(directory, 'profile');
	const preferences = path.join(profile, 'MapGyver', 'preferences.json');
	await mkdir(path.dirname(preferences), { recursive: true });
	run(executable, [
		'--role',
		'gpu-preferences',
		'--file',
		preferences,
		'--selected',
		adapterKey(adapterEntry.id)
	]);
	const native = await openNativeEditor({
		appDataDirectory: profile,
		environment: { MAPGYVER_NATIVE_DIAGNOSTICS: traces }
	});
	const { page } = native;
	const tab = (label) => page.getByRole('tab').filter({ hasText: new RegExp(`^${label}$`) });
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	let token;
	let stage = 'open legacy project';
	let summary;
	let sequence = 0;
	const cycles = [];
	const cohorts = [];
	const coverage = {};
	const outputs = [];
	const sender = `MapGyverParticleTest-${randomUUID()}`;
	async function post(route, body) {
		const response = await fetch(`${native.base}/api/ui/${route}`, {
			method: 'POST',
			headers: {
				'Content-Type': 'application/json',
				...(token ? { Authorization: `Bearer ${token}` } : {})
			},
			body: JSON.stringify(body),
			signal: AbortSignal.timeout(8000)
		});
		const value = await response.json();
		assert(response.ok, `${route}: ${JSON.stringify(value)}`);
		return value;
	}
	async function intent(request, success = true) {
		const ack = await post('intent', request);
		assert.equal(ack.success, success, JSON.stringify(ack));
		return ack;
	}
	const edit = async (type, payload) =>
		(
			await intent({
				kind: 'invokeAppOperation',
				namespace: `mapgyver.${type}`,
				operation: 'edit',
				payload
			})
		).result.value;
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const children = (nodes, owner) => nodes.filter((node) => owner.children.includes(node.node_id));
	const child = (nodes, owner, id) => {
		const leaf = particleChild(nodes, owner, id);
		assert(leaf, `${id} must exist under ${owner.node_type}`);
		return leaf;
	};
	const objects = (nodes, owner, type) =>
		children(nodes, owner).filter((node) => node.node_type === scope + type);
	const set = (leaf, value, success = true) =>
		intent({ kind: 'setParam', node: leaf.node_id, value, behaviour: 'Append' }, success);
	const screen = async () =>
		(await edit('screens', { kind: 'InspectManager' })).snapshot.screens[0];
	const configure = (screen, extent) =>
		edit('screens', {
			kind: 'ConfigureScreen',
			screen: screen.id,
			definition: {
				enabled: true,
				target: { kind: 'Spout', sender, extent },
				frame_rate: { kind: 'Explicit', fps: 60 },
				anti_aliasing: 'Raw'
			}
		});
	const load = async (file) =>
		assert.equal(path.resolve((await post('project-load', { path: file })).path), file);
	async function sceneFor(media) {
		const nodes = await graph();
		const owner = nodes.find(({ uuid }) => uuid === media.id);
		assert(owner);
		return { nodes, owner, scene: child(nodes, owner, 'particle_scene') };
	}
	async function selectPreview(label) {
		await tab('Medias').click();
		await manager.getByRole('button', { name: label, exact: true }).click();
		await tab('Media Preview').click();
		await page
			.locator(
				'[data-panel-id="media-preview"] .native-preview[data-preview-state="available"][data-preview-installed="true"]'
			)
			.first()
			.waitFor({ timeout: 12000 });
	}
	function capture(label, extent) {
		const folder = path.join(directory, `${sequence++}-${label}`);
		const result = run(executable, [
			'--role',
			'pixels',
			'--adapter',
			String(adapterIndex),
			'--name',
			sender,
			'--directory',
			folder
		]);
		assert.deepEqual(JSON.parse(result), { ...extent, retired: true });
		return JSON.parse(
			run('python', [
				'apps/mapgyver/tests/native/particle_media_pixels.py',
				'screen',
				path.join(folder, 'pixels.png')
			])
		);
	}
	async function lastStep(capacity) {
		const logs = await traceRows(traces);
		const pools = uniquePools(logs);
		const active = [...pools].filter(([, p]) => !p.released && p.bytes === poolBytes(capacity));
		if (active.length !== 1) return null;
		const [storage] = active[0];
		return (
			logs
				.flat()
				.findLast(
					({ event }) => event?.Procedure?.storage === storage && event.Procedure.step_ns > 0
				)?.event.Procedure ?? null
		);
	}
	try {
		token = (await post('session', {})).token;
		await load(legacy);
		const [old] = (await edit('media', { kind: 'InspectManager' })).snapshot.media;
		const oldScene = await sceneFor(old);
		assert.equal(
			objects(oldScene.nodes, oldScene.scene, 'emitter').length,
			1,
			'sparse project restores its original declared emitter'
		);
		assert.equal(objects(oldScene.nodes, oldScene.scene, 'behavior_definition').length, 0);
		await selectPreview(old.label);
		const adapter = await observeNativeAdapter(page, hardware);
		assert.equal(adapter.key, adapterKey(adapterEntry.id));
		assert.equal(adapter.index, adapterIndex);
		let display = await screen();
		assert.deepEqual(display.surfaces[0].definition.source, old.channels[0].reference);
		await configure(display, smokeExtent);
		const oldA = await capture('older-project', smokeExtent);
		const oldB = await capture('older-project', smokeExtent);
		assert(
			oldA.particles > 50 && oldB.particles > 50 && oldA.hash !== oldB.hash,
			'legacy output visibly animates'
		);
		outputs.push({ old: [oldA, oldB] });

		stage = 'open the shipped example and observe the actual GLSL program';
		await load(example);
		const [media] = (await edit('media', { kind: 'InspectManager' })).snapshot.media;
		assert.equal(media.label, 'Particle Spirals');
		let current = await sceneFor(media);
		assert.equal(objects(current.nodes, current.scene, 'emitter').length, 2);
		assert.equal(objects(current.nodes, current.scene, 'behavior_definition').length, 2);
		assert.equal(objects(current.nodes, current.scene, 'behavior_instance').length, 3);
		await tab('Medias').click();
		await manager.getByRole('button', { name: media.label, exact: true }).click();
		await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
		const panel = page.locator('[data-panel-id="particle-editor"]');
		const selected = objects(current.nodes, current.scene, 'behavior_definition')[0];
		await panel.locator(`[data-tree-node-id="${selected.node_id}"] .outliner-item-label`).click();
		await page.locator(`.inspector-header[data-node-id="${selected.node_id}"]`).waitFor();
		const status = panel.locator('[data-particle-compile-status]');
		await until(
			'authored compiled program',
			() => status.innerText().catch(() => ''),
			(value) => {
				assert(!value.startsWith('GLSL compile failed'), value);
				return value.startsWith('GLSL behaviors ready');
			}
		);
		display = await screen();
		assert.equal(
			display.definition.enabled,
			false,
			'the shipped example does not need an enabled Screen'
		);
		assert.deepEqual(display.surfaces[0].definition.source, media.channels[0].reference);
		await configure(display, smokeExtent);
		const tinted = (image) =>
			image.red.count > 30 && image.green.count > 30 && image.transparent > 10000;
		const first = await until(
			'both authored streams',
			() => capture('example', smokeExtent),
			tinted
		);
		const next = await until(
			'both streams visibly advance',
			() => capture('example', smokeExtent),
			(image) => tinted(image) && first.rgbaHash !== image.rgbaHash
		);
		outputs.push({ example: [first, next] });

		stage = 'audit typed parameter coverage and verify capacity bounds';
		for (const type of ['directional_force', 'vortex']) {
			const result = await intent({
				kind: 'createUserItem',
				parent: current.scene.node_id,
				node_type: scope + type
			});
			assert(result.created_node?.uuid);
		}
		current = await sceneFor(media);
		const shapeLeaves = objects(current.nodes, current.scene, 'emitter').map((owner) =>
			child(current.nodes, owner, 'shape')
		);
		const camera = objects(current.nodes, current.scene, 'camera')[0];
		const projection = child(current.nodes, camera, 'projection');
		for (const shape of shapeLeaves) await set(shape, { Enum: 'Box' });
		await set(projection, { Enum: 'Orthographic' });
		const conditional = await sceneFor(media);
		const coverageGraph = [
			...current.nodes,
			...conditional.nodes.filter(({ uuid }) => !current.nodes.some((node) => node.uuid === uuid))
		];
		for (const [type, types] of Object.entries(paramTypes)) {
			const owners =
				type === 'particles' ? [child(current.nodes, current.scene, 'particles')] : objects(current.nodes, current.scene, type);
			assert(owners.length > 0);
			coverage[type] = [];
			for (const owner of owners) {
				for (const [name, expected] of Object.entries(types)) {
					const conditionalOwner = conditional.nodes.find(({ uuid }) => uuid === owner.uuid);
					const leaf = coverageGraph.find(
						(node) =>
							node.decl_id === name &&
							(owner.children.includes(node.node_id) ||
								conditionalOwner?.children.includes(node.node_id))
					);
					assert(leaf && expected in leaf.data.param.value, `${type}.${name} must be ${expected}`);
				}
				coverage[type].push(Object.keys(types));
			}
		}
		for (const type of ['behavior_definition', 'behavior_instance']) {
			const declarations = objects(current.nodes, current.scene, type).map((owner) =>
				children(current.nodes, owner)
					.filter(({ decl_id }) => decl_id?.startsWith('glsl/'))
					.map((leaf) => [leaf.decl_id, Object.keys(leaf.data.param.value)[0]])
			);
			assert(
				declarations.every(
					(inputs) =>
						inputs.length > 0 &&
						inputs.every(([name, value]) => value === (name === 'glsl/center' ? 'Vec3' : 'Float'))
				)
			);
			coverage[`${type}_inputs`] = declarations;
		}
		const sampleDefinition = (
			await intent({
				kind: 'createUserItem',
				parent: current.scene.node_id,
				node_type: scope + 'behavior_definition',
				label: 'Color declaration audit'
			})
		).created_node;
		await edit('media', {
			kind: 'DeclareParticleBehaviorInput',
			definition: sampleDefinition.uuid,
			symbol: 'tint',
			input_type: 'Color',
			role: 'None'
		});
		const { instance } = await edit('media', {
			kind: 'InstantiateParticleBehavior',
			definition: sampleDefinition.uuid
		});
		const colorGraph = await graph();
		const instanceNode = colorGraph.find(({ uuid }) => uuid === instance);
		for (const node of [
			colorGraph.find(({ uuid }) => uuid === sampleDefinition.uuid),
			instanceNode
		]) {
			assert('Color' in child(colorGraph, node, 'glsl/tint').data.param.value);
		}
		coverage.behavior_color_default_and_instance = true;
		await intent({ kind: 'removeNode', node: instanceNode.node_id });
		await intent({ kind: 'removeNode', node: sampleDefinition.node_id });
		for (const shape of shapeLeaves) await set(shape, { Enum: 'Point' });
		await set(projection, { Enum: 'Perspective' });
		for (const type of ['directional_force', 'vortex']) {
			for (const node of objects(current.nodes, current.scene, type))
				await intent({ kind: 'removeNode', node: node.node_id });
		}
		const param = (name) => child(current.nodes, child(current.nodes, current.scene, 'particles'), name);
		const capacity = param('capacity');
		for (const [requested, admitted] of [
			[0, 1],
			[65537, 65537]
		]) {
			await set(capacity, { Int: requested });
			assert.deepEqual(
				(await graph()).find(({ uuid }) => uuid === capacity.uuid).data.param.value,
				{ Int: admitted }
			);
		}
		await set(capacity, { Int: 768 });

		stage = 'collect fixed-capacity native samples';
		await selectPreview(media.label);
		await set(param('point_size'), { Float: 4 });
		for (const emitter of objects(current.nodes, current.scene, 'emitter')) {
			// Prewarm targets at least 72,000 births, saturating every benchmark sample.
			await set(child(current.nodes, emitter, 'rate'), { Float: 1500 });
			await set(child(current.nodes, emitter, 'lifetime'), { Float: 24 });
		}
		for (const extent of extents) {
			await edit('media', {
				kind: 'ConfigureMediaResolution',
				media: media.id,
				size: { kind: 'Fixed', extent }
			});
			const configured = await edit('media', {
				kind: 'InspectChannel',
				reference: media.channels[0].reference
			});
			assert.deepEqual(configured.snapshot.definition.size, { kind: 'Fixed', extent });
			await configure(display, extent);
			for (const count of counts) {
				stage = `${extent.width}x${extent.height}, ${count} capacity`;
				await set(capacity, { Int: count });
				await set(param('reset'), { Trigger: [] });
				assert.deepEqual(
					(await graph()).find(({ uuid }) => uuid === capacity.uuid).data.param.value,
					{ Int: count }
				);
				await delay(settleMs);
				const begin = await until('first content timestamp', () => lastStep(count), Boolean);
				await delay(sampleMs);
				const end = await until(
					'final content timestamp',
					() => lastStep(count),
					(p) => p?.storage === begin.storage && p.token.serial > begin.token.serial
				);
				cohorts.push({ extent, count, storage: begin.storage, begin: begin.token, end: end.token });
			}
		}

		stage = 'repeated create, publish, delete and live retirement';
		await configure(display, smokeExtent);
		for (let cycle = 0; cycle < 3; cycle++) {
			const previous = uniquePools(await traceRows(traces));
			const label = `Particle cycle ${cycle + 1}`;
			const { reference } = await edit('media', {
				kind: 'CreateMedia',
				media_kind: 'ParticleSystem',
				label
			});
			await edit('screens', {
				kind: 'DropSource',
				screen: display.id,
				surface: display.surfaces[0].reference.surface,
				source: reference.media
			});
			assert((await capture('created', smokeExtent)).particles > 50);
			const pools = await until(
				'new default allocation',
				async () => [...uniquePools(await traceRows(traces))],
				(rows) =>
					rows.some(
						([id, pool]) => !previous.has(id) && pool.bytes === poolBytes(768) && !pool.released
					)
			);
			const [storage] = pools.find(
				([id, pool]) => !previous.has(id) && pool.bytes === poolBytes(768) && !pool.released
			);
			const owner = (await graph()).find(({ uuid }) => uuid === reference.media);
			await intent({ kind: 'removeNode', node: owner.node_id });
			await until(
				'Screen clears after deletion',
				() => capture('deleted', smokeExtent),
				({ transparent }) => transparent === smokeExtent.width * smokeExtent.height
			);
			await until(
				'pool released before shutdown',
				async () => uniquePools(await traceRows(traces)),
				(rows) => rows.get(storage)?.released
			);
			cycles.push(storage);
		}

		stage = 'reload shipped example after pressure';
		await load(example);
		const [reloaded] = (await edit('media', { kind: 'InspectManager' })).snapshot.media;
		assert.deepEqual(reloaded.channels[0].reference, media.channels[0].reference);
		display = await screen();
		await selectPreview(reloaded.label);
		await configure(display, smokeExtent);
		const restored = await until(
			'restored authored streams',
			() => capture('reload', smokeExtent),
			tinted
		);
		outputs.push({ reloaded: restored });
		summary = { adapter, cycles, coverage, outputs };
	} catch (error) {
		await writeFile(
			path.join(directory, 'page.txt'),
			await page
				.locator('body')
				.innerText()
				.catch(() => '')
		);
		await writeFile(
			path.join(directory, 'failure.json'),
			JSON.stringify({ stage, error: String(error), log: native.log() }, null, 2)
		);
		throw error;
	} finally {
		await native.close();
	}
	try {
		summary.cohorts = analyzeParticleQualification(
			await traceRows(traces, true),
			cohorts,
			uniquePools
		);
		await writeFile(path.join(directory, 'result.json'), JSON.stringify(summary, null, 2));
		console.log(JSON.stringify({ directory, adapter: summary.adapter, cohorts: summary.cohorts }));
	} catch (error) {
		await writeFile(
			path.join(directory, 'failure.json'),
			JSON.stringify({ stage: 'analyze completed capture', error: String(error), cohorts }, null, 2)
		);
		throw error;
	}
	return summary;
}

await mkdir(root, { recursive: true });
const selected =
	process.argv[3] === undefined ? adapters.map((_, i) => i) : [Number(process.argv[3])];
assert(
	selected.length > 0 && selected.every((n) => Number.isInteger(n) && adapters[n]),
	'Select an enumerated hardware adapter'
);
const available = adapters.map(({ description, vendor_id, device_id }) => ({
	description,
	vendor_id,
	device_id
}));
const results = [];
for (const index of selected) results.push(await qualify(index));
assert.equal(await hash(example), exampleHash, 'Qualification changed the packaged project');
await writeFile(
	path.join(root, 'qualification.json'),
	JSON.stringify(
		{
			host: { platform: process.platform, arch: process.arch, release: release() },
			method: { settleMs, sampleMs, extents, counts, power: hardware.ac_line_status },
			available,
			sha256,
			results
		},
		null,
		2
	)
);
