import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInstalledMedia } from './installed-media.mjs';
import { localGenerationModel } from './local-generation-model.mjs';
import { authoredEntities, fixtureReply, manualScene } from './previs-evaluation-scenes.mjs';

const [output, publisher, providerDirectory, mode, ...extra] = process.argv.slice(2);
assert(
	output && publisher && providerDirectory && (!mode || mode === '--official') && !extra.length,
	'Supply an evidence directory, Previs archive, provider directory and optionally --official'
);
const catalogInstall = mode === '--official';
const providerNames = catalogInstall
	? ['mechanisms', 'sections']
	: ['mechanisms', 'sections', 'organic-growth', 'safe-frame', 'joint-motion'];
const packages = [
	{ name: 'previs', packageId: 'studio.previs', archive: resolve(publisher) },
	...providerNames.map((name) => ({
		name,
		packageId: 'lab.' + name,
		archive: resolve(providerDirectory, name + '.golden-extension')
	}))
];
const root = resolve(output);
await mkdir(root);
const publisherId = packages[0].packageId;
const digest = (bytes) => createHash('sha256').update(bytes).digest('hex');
const archives = Object.fromEntries(
	await Promise.all(
		packages.map(async ({ packageId, archive }) => [packageId, digest(await readFile(archive))])
	)
);
const publisherDigest = archives[publisherId];
const phases = [];
let installedProfile;
let hostDigest;
if (!catalogInstall) {
	const standalone = await openInstalledMedia(packages.slice(0, 1), {
		outputDirectory: join(root, 'publisher')
	});
	try {
		hostDigest = standalone.proof.host;
		await standalone.native.page.getByRole('button', { name: 'Open File menu' }).waitFor();
		phases.push(await observeInstallation(standalone, 'publisher only', [publisherId]));
		installedProfile = extensionStore(standalone);
	} finally {
		await standalone.native.close();
	}
}

const providerEditor = await openInstalledMedia(catalogInstall ? [] : packages.slice(1), {
	installedProfile,
	outputDirectory: join(root, 'providers')
});
const {
	native,
	proof,
	errors,
	session,
	post,
	intent,
	set,
	refresh,
	node,
	child,
	children,
	verifyHost
} = providerEditor;
hostDigest ??= proof.host;
proof.archives = archives;
proof.phases = phases;
const { page } = native;
let retainedProject;
const model = await localGenerationModel('fixture/previs-addons', {
	check(payload) {
		assert(payload.response_format.json_schema.strict);
		assert.equal(typeof payload.messages[1].content, 'string');
	}
});

try {
	await session();
	await page.getByRole('button', { name: 'Open File menu' }).click();
	await page.getByRole('menuitem', { name: /Manage Extensions/ }).click();
	const manager = page.getByRole('dialog', { name: 'Extensions', exact: true });
	if (catalogInstall) proof.publishedInstallation = await installPublishedLeaf(manager);
	await manager.getByRole('button', { name: 'Installed', exact: true }).click();
	for (const { packageId } of packages) {
		await manager
			.locator(`[data-extension-id="${packageId}"]`)
			.getByText('Active', { exact: true })
			.waitFor();
	}
	await manager.getByRole('button', { name: 'Close', exact: true }).click();
	phases.push(
		await observeInstallation(
			providerEditor,
			'providers installed',
			packages.map(({ packageId }) => packageId)
		)
	);

	const { reference } = await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: {
			kind: 'CreateMediaByType',
			media_type: 'blueprint::extensions::studio.previs:source',
			label: 'Independent providers'
		}
	});
	await refresh();
	const media = () => node(reference.media);
	const settings = () => child(child(media(), 'parameters'), 'extension_settings');
	const timeline = child(media(), 'timeline');
	await set(child(timeline, 'fps'), { Int: 24 });
	await set(child(timeline, 'duration_ms'), { Float: 2000 });
	const camera = child(settings(), 'camera');
	await set(child(camera, 'eye'), { Vec3: [0, 0, 0] });
	await set(child(camera, 'target'), { Vec3: [0, 0, 1] });
	await set(child(camera, 'fov'), { Float: 90 });
	const open = async (name) => {
		await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
		await page
			.locator(`section[data-panel-id="media-manager"] [data-tree-node-id="${media().node_id}"]`)
			.first()
			.getByRole('button', { name, exact: true })
			.click();
	};
	const preferences = (await post('snapshot', { scope: 'wholeGraph' })).nodes.find(
		({ decl_id }) => decl_id === 'ai_providers'
	);
	await set(child(preferences, 'provider'), { Enum: 'lm_studio' });
	const local = child(preferences, 'lm_studio');
	await set(child(local, 'model'), { Str: model.model });
	await set(child(local, 'port'), { Int: model.port });
	await set(child(local, 'retry_invalid'), { Bool: false });
	const generation = () => child(settings(), 'generation');
	const dialog = page.getByRole('dialog', { name: /Generate.*Independent providers/ });
	const generate = async (brief, scope, operation) => {
		await set(child(generation(), 'brief'), { Str: brief });
		await set(child(generation(), 'scope'), { Enum: scope });
		model.replyWith(({ messages }) => {
			const prompt = JSON.parse(messages[1].content);
			const response = fixtureReply({ id: brief, parts: [] }, prompt);
			return { ...response, authoring: { kind: 'scene', operations: [operation(prompt)] } };
		});
		await open('Generate with AI');
		await dialog.getByRole('button', { name: 'Generate', exact: true }).click();
		const apply = dialog.getByRole('button', { name: 'Apply changes', exact: true });
		await apply.or(dialog.getByRole('alert')).first().waitFor({ timeout: 45000 });
		assert((await apply.isVisible()) && (await apply.isEnabled()), await dialog.innerText());
		await apply.click();
		await dialog.waitFor({ state: 'hidden' });
		await refresh();
	};
	await generate(
		'Build one Hinged panel bank from the installed mechanical recipe.',
		'create',
		(prompt) => {
			const recipe = prompt.recipes.find(({ label }) => label === 'Hinged panel bank');
			assert(recipe);
			return {
				action: 'use-recipe',
				key: 'panel-bank',
				alias: recipe.alias,
				position: [0, 0, 4],
				rotation: [0, 0, 0],
				args: [
					{ kind: 'number', key: 'width', unit: 'm', value: 1.5 },
					{ kind: 'integer', key: 'panels', unit: 'scalar', value: 1 }
				]
			};
		}
	);
	const rows = (name) => {
		const collection = child(settings(), name);
		return name === 'entities' ? authoredEntities(children, collection) : children(collection);
	};
	const [face] = rows('surfaces');
	const [hinge] = rows('joints');
	const pin = child(hinge, 'child').data.param.value.Reference.uuid;
	assert.equal(rows('entities').length, 3);
	assert.equal(rows('joints').length, 1);
	assert.equal(rows('surfaces').length, 1);
	const dimensions = () => child(node(face.uuid), 'dimensions').data.param.value.Vec3;
	assert.deepEqual(dimensions(), [1.5, 2, 0.06]);
	assert.equal(
		child(rows('origins')[0], 'implementation').data.param.value.Str,
		'lab.mechanisms:hinged-panels'
	);

	const width = rows('controls').find((row) => row.meta.label === 'Panel width');
	await set(child(width, 'number_value'), { Float: 2 });
	await generate('Rebuild the Hinged panel bank using its edited width.', 'edit', (prompt) => {
		const generator = prompt.generators.find(({ available }) => available);
		assert(generator);
		return { action: 'rebuild', key: 'rebuild-panel', target: generator.alias };
	});
	assert.deepEqual(dimensions(), [2, 2, 0.06]);

	const proposal = (request) =>
		page.evaluate(
			({ media, request }) =>
				window.__TAURI_INTERNALS__.invoke('plugin:mapgyver-media-preview|media_proposal', {
					media,
					request
				}),
			{ media: reference.media, request }
		);
	const draft = await proposal({ kind: 'begin' });
	const target = draft.snapshot.items.find(
		({ label, branch }) => label === 'Pivot 1' && branch === 'row'
	);
	assert(target);
	const mount = draft.snapshot.items.find(
		({ label, parent }) => label === 'Panel mount' && parent?.fields[0] === 'entities'
	);
	assert(mount);
	const carrierLabel = 'Moving capsule';
	const carrier = manualScene(
		{
			id: 'Carrier root',
			parts: [
				{
					label: carrierLabel,
					shape: 'capsule',
					position: [0, -1.65, 4],
					size: [0.55, 1.3, 0.55],
					color: [0.2, 0.65, 0.52, 1]
				}
			],
			tracks: [
				{
					label: carrierLabel,
					property: 'position',
					startS: 0,
					endS: 2,
					from: [0, -1.65, 4],
					to: [1, -1.65, 4]
				}
			]
		},
		draft.snapshot,
		24
	);
	const carrierHandle = carrier.changes.find(
		({ kind, label }) => kind === 'create' && label === carrierLabel
	).handle;
	const changes = [
		...carrier.changes,
		{
			kind: 'move',
			handle: mount.handle,
			parent: { handle: carrierHandle, fields: [] }
		},
		{
			kind: 'set',
			at: { handle: mount.handle, fields: ['position'] },
			value: { kind: 'vec3', value: [0, 1.65, 0] }
		},
		{
			kind: 'create',
			handle: 'hinge-track',
			parent: { handle: 'hinge-clip', fields: ['tracks'] },
			branch: 'row',
			label: 'Hinge rotation'
		},
		{
			kind: 'reference',
			at: { handle: 'hinge-track', fields: ['target'] },
			target: { handle: target.handle, fields: [] }
		},
		...[
			['property', 'str', 'rotation'],
			['channel', 'enum', 'rotation'],
			['unit', 'enum', 'deg'],
			['interpolation', 'enum', 'angular'],
			['start_s', 'float', 0],
			['end_s', 'float', 2],
			['from_vector', 'vec3', [0, 0, 0]],
			['to_vector', 'vec3', [0, 65, 0]]
		].map(([field, kind, value]) => ({
			kind: 'set',
			at: { handle: 'hinge-track', fields: [field] },
			value: { kind, value }
		}))
	];
	const staged = await proposal({
		kind: 'preview',
		session: draft.session,
		changes,
		timelineAppend: [
			...carrier.timelineAppend,
			{
				handle: 'hinge-layer',
				label: 'Hinge',
				clips: [{ handle: 'hinge-clip', label: 'Hinge rotation', startFrame: 0, endFrame: 48 }]
			}
		]
	});
	const inspected = await proposal({ kind: 'inspect', review: staged.review });
	assert(inspected.canApply, JSON.stringify(inspected.diff.diagnostics));
	assert.deepEqual(await proposal({ kind: 'apply', review: staged.review }), { applied: true });
	await refresh();
	phases.push(
		await observeInstallation(
			providerEditor,
			'scene composed and rebuilt',
			packages.map(({ packageId }) => packageId)
		)
	);
	proof.cases.push({
		installed: packages.map(({ packageId }) => packageId),
		rebuiltDimensions: dimensions()
	});
	const retained = sceneRows(providerEditor, reference.media);
	const active = new Set(packages.map(({ packageId }) => packageId));
	const retired = await applyManagementPlan(page, { kind: 'disable', package: 'lab.sections' });
	active.delete('lab.sections');
	assert.deepEqual(Object.keys(retired.status.active).sort(), [...active].sort());
	phases.push(
		await observeInstallation(providerEditor, 'section provider unavailable', [...active])
	);
	for (const name of ['sections', ...providerNames.filter((name) => name !== 'sections')]) {
		const packageId = 'lab.' + name;
		const removed = await applyManagementPlan(page, {
			kind: 'planRemove',
			package: packageId,
			disableOnly: false,
			cascade: false,
			removeOrphans: false
		});
		active.delete(packageId);
		assert(!Object.hasOwn(removed.status.installed, packageId));
		phases.push(await observeInstallation(providerEditor, 'removed ' + packageId, [...active]));
	}
	await refresh();
	assert.deepEqual(sceneRows(providerEditor, reference.media), retained);
	const withoutProviders = join(root, 'Previs without providers.mapgyver');
	assert((await post('project-save', { path: withoutProviders })).ok);
	retainedProject = {
		path: withoutProviders,
		media: reference.media,
		scene: retained,
		face: face.uuid,
		pin,
		mount: rows('entities').find((row) => row.meta.label === 'Panel mount').uuid,
		carrier: rows('entities').find((row) => row.meta.label === carrierLabel).uuid
	};
	proof.cases.push({ removedProviders: providerNames.length, retainedAuthoredRows: true });
	assert.deepEqual(errors, []);
	await verifyHost();
} catch (error) {
	await page.screenshot({ path: join(root, 'failed.png') }).catch(() => {});
	await writeFile(join(root, 'failure.log'), errors.join('\n') + '\n' + native.log());
	throw error;
} finally {
	await model.close();
	await native.close();
}

await replayWithoutProviders(retainedProject);
await writeFile(join(root, 'proof.json'), JSON.stringify(proof, null, 2) + '\n');
console.log(JSON.stringify(proof));

function extensionStore(editor) {
	return join(editor.root, 'profile', 'MapGyver', 'extensions');
}

function manage(page, request) {
	return page.evaluate(
		(request) => window.__TAURI_INTERNALS__.invoke('manage_extensions', { request }),
		request
	);
}

async function installPublishedLeaf(manager) {
	const leaf = 'lab.sections';
	const envelope = JSON.parse(await readFile('catalog/v1.json', 'utf8'));
	const payload = Buffer.from(envelope.payload, 'base64');
	const index = digest(payload);
	const catalog = JSON.parse(payload);
	const release = catalog.packages
		.find(({ id }) => id === leaf)
		?.releases.find(({ sha256, withdrawn }) => !withdrawn && sha256 === archives[leaf]);
	assert(release, 'The signed catalog must list the qualified leaf archive');
	const before = await manage(page, { kind: 'status' });
	assert.deepEqual(before.status.installed, {});
	await manager.getByRole('button', { name: 'Available', exact: true }).click();
	await manager
		.getByRole('combobox', { name: 'Release of ' + leaf, exact: true })
		.selectOption(release.manifest.version, { timeout: 30000 });
	await manager
		.getByRole('article')
		.filter({ hasText: leaf })
		.getByRole('button', { name: /Review install/ })
		.click();
	const review = manager.getByRole('region', { name: 'Review installation' });
	await review.waitFor({ timeout: 45000 });
	const text = await review.innerText();
	for (const [id, hash] of Object.entries(archives)) {
		assert(text.includes(id) && text.includes(hash), `Review is missing ${id} at ${hash}`);
	}
	assert.equal((text.match(/· Requested/g) ?? []).length, 1);
	assert.match(text, /lab\.sections\s*· Requested/);
	const apply = review.getByRole('button', { name: 'Install and enable', exact: true });
	assert(await apply.isDisabled());
	for (const approval of await review.getByRole('checkbox', { name: /Required$/ }).all()) {
		await approval.check();
	}
	for (const label of [
		'service · scene-plan · Optional',
		'Send prompts to your AI provider · scene-plan · Optional'
	]) {
		await review.getByRole('checkbox', { name: label, exact: true }).check();
	}
	assert.deepEqual((await manage(page, { kind: 'status' })).status.installed, {});
	await apply.click();
	await review.waitFor({ state: 'hidden', timeout: 45000 });
	await manager.getByRole('button', { name: 'Installed', exact: true }).click();
	await manager
		.locator(`[data-extension-id="${leaf}"]`)
		.getByText('Active', { exact: true })
		.waitFor();
	const { status } = await manage(page, { kind: 'status' });
	assert.deepEqual(Object.keys(status.active).sort(), Object.keys(archives).sort());
	const graph = status.locked;
	for (const [id, hash] of Object.entries(archives)) assert.equal(graph[id].digest, hash);
	assert.deepEqual(
		Object.keys(graph).filter((id) => graph[id].root),
		[leaf]
	);
	assert.deepEqual(
		graph[leaf].dependencies.map(({ id }) => id),
		['lab.mechanisms']
	);
	assert.deepEqual(
		graph['lab.mechanisms'].dependencies.map(({ id }) => id),
		[publisherId]
	);
	for (const id of [leaf, publisherId]) {
		assert.equal(graph[id].provenance.kind, 'official');
		assert.equal(graph[id].provenance.index, index);
	}
	const saved = JSON.parse(
		await readFile(join(extensionStore(providerEditor), 'profile.json'), 'utf8')
	);
	const grants = saved.grants.filter(({ package: id }) => id === publisherId);
	assert(grants.every(({ digest: hash }) => hash === publisherDigest));
	assert.deepEqual(
		grants.map(({ permission }) => `${permission.kind}:${permission.scope}`).sort(),
		['aiGeneration:scene-plan', 'gpu:triangles', 'service:scene-plan']
	);
	return { requested: leaf, index, sequence: catalog.sequence, graph, grants: saved.grants };
}

async function applyManagementPlan(page, request) {
	const draft = await manage(page, request);
	assert.equal(draft.kind, 'plan');
	const committed = await manage(page, {
		kind: 'commitPlan',
		plan: draft.review.plan,
		approvals: [],
		native: []
	});
	assert.equal(committed.kind, 'status');
	assert(!committed.status.activeButUnsaved);
	return committed;
}

async function observeInstallation(editor, phase, expected) {
	await editor.verifyHost();
	assert.equal(editor.proof.host, hostDigest);
	const { status } = await manage(editor.native.page, { kind: 'status' });
	assert.deepEqual(Object.keys(status.active).sort(), [...expected].sort());
	for (const id of expected) {
		assert.equal(status.active[id].selection.digest, archives[id]);
	}
	return {
		phase,
		host: editor.proof.host,
		previs: status.active[publisherId].selection.digest,
		active: Object.keys(status.active).sort(),
		installed: Object.keys(status.installed).sort()
	};
}

function sceneRows({ child, children, node }, mediaId) {
	const media = node(mediaId);
	const settings = child(child(media, 'parameters'), 'extension_settings');
	const timeline = child(media, 'timeline');
	// References retain their target UUID. Saving also refreshes the cached path after a move.
	const snapshot = (row) => ({
		uuid: row.user_role === 'itemRoot' || !row.decl_id ? row.uuid : undefined,
		declaration: row.decl_id,
		type: row.node_type,
		label: row.meta.label,
		enabled: row.meta.enabled,
		value: row.data?.param?.value?.Reference
			? { Reference: { uuid: row.data.param.value.Reference.uuid } }
			: row.data?.param?.value,
		children: (row.node_type === 'golden.timeline.clip'
			? children(row).toSorted((a, b) => a.decl_id.localeCompare(b.decl_id))
			: children(row)
		).map(snapshot)
	});
	return [
		...[
			'entities',
			'geometries',
			'materials',
			'surfaces',
			'joints',
			'sockets',
			'controls',
			'origins'
		].map((name) => child(settings, name)),
		...children(timeline).filter(({ node_type }) => node_type === 'golden.timeline.clips')
	].map(snapshot);
}

async function replayWithoutProviders(retained) {
	const cold = await openInstalledMedia([], {
		installedProfile: extensionStore(providerEditor),
		outputDirectory: join(root, 'reopened')
	});
	const { page } = cold.native;
	try {
		await cold.session();
		await page.getByRole('button', { name: 'Open File menu' }).waitFor();
		const reopened = await observeInstallation(cold, 'restarted without providers', [publisherId]);
		assert.deepEqual(reopened.installed, [publisherId]);
		phases.push(reopened);
		assert.equal((await cold.post('project-load', { path: retained.path })).path, retained.path);
		await cold.refresh();
		const capture = () => sceneRows(cold, retained.media);
		assert.deepEqual(capture(), retained.scene);
		const dimensions = () => cold.child(cold.node(retained.face), 'dimensions');
		const original = dimensions().data.param.value.Vec3;
		const edited = [original[0], original[1] + 0.25, original[2]];
		await cold.set(dimensions(), { Vec3: edited });
		await cold.refresh();
		assert.deepEqual(dimensions().data.param.value.Vec3, edited);
		await cold.intent({ kind: 'undo' });
		await cold.refresh();
		assert.deepEqual(capture(), retained.scene);
		await cold.intent({ kind: 'redo' });
		await cold.refresh();
		assert.deepEqual(dimensions().data.param.value.Vec3, edited);
		const changed = capture();
		const path = join(root, 'Edited without providers.mapgyver');
		assert((await cold.post('project-save', { path })).ok);
		await cold.post('project-new', {});
		assert.equal((await cold.post('project-load', { path })).path, path);
		await cold.refresh();
		assert.deepEqual(capture(), changed);
		const playback = await verifyPlayback(cold, retained);
		assert.deepEqual(cold.errors, []);
		phases.push(await observeInstallation(cold, 'scene edited and replayed', [publisherId]));
		proof.cases.push({
			editedDimensions: edited,
			undoRedo: true,
			savedWithoutProviders: true,
			playback
		});
	} catch (error) {
		await page.screenshot({ path: join(root, 'reopen-failed.png') }).catch(() => {});
		await writeFile(
			join(root, 'reopen-failure.log'),
			cold.errors.join('\n') + '\n' + cold.native.log()
		);
		throw error;
	} finally {
		await cold.native.close();
	}
}

async function verifyPlayback(editor, retained) {
	const { page } = editor.native;
	const media = editor.node(retained.media);
	await editor.intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: {
			kind: 'ConfigureMediaResolution',
			media: retained.media,
			size: { kind: 'Fixed', extent: { width: 640, height: 360 } }
		}
	});
	await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
	await page
		.locator(`section[data-panel-id="media-manager"] [data-tree-node-id="${media.node_id}"]`)
		.first()
		.getByRole('button', { name: 'Open Previs Editor', exact: true })
		.click();
	const scene = page.locator('[data-panel-id="scene-editor:studio.previs:scene"]');
	const sample = () =>
		editor.intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'spatialScene',
			payload: { media: media.node_id }
		});
	const rotation = ({ graph }) => graph.find(({ id }) => id === retained.pin).rotation;
	const timeline = editor.child(media, 'timeline');
	await editor.set(editor.child(timeline, 'position_ms'), { Float: 0 });
	const start = await awaitPose(sample, (pose) => Number(pose.at) === 0);
	const initialRotation = rotation(start);
	const part = ({ graph }, id) => graph.find((row) => row.id === id);
	assert.equal(part(start, retained.mount).parent, retained.carrier);
	const movement = (end, id) =>
		part(end, id).origin.map((value, i) => value - part(start, id).origin[i]);
	await scene.getByRole('button', { name: 'Play scene', exact: true }).click();
	const moved = await awaitPose(sample, (pose) => {
		const current = rotation(pose);
		const similarity = Math.abs(
			initialRotation.reduce((dot, item, i) => dot + item * current[i], 0)
		);
		return (
			Number(pose.at) >= 300e6 && similarity < 0.999 && movement(pose, retained.carrier)[0] > 0.1
		);
	});
	assert.equal(part(moved, retained.mount).parent, retained.carrier);
	const carrierMovement = movement(moved, retained.carrier);
	assert(
		movement(moved, retained.mount).every((value, i) => Math.abs(value - carrierMovement[i]) < 1e-5)
	);
	await scene.getByRole('button', { name: 'Pause scene', exact: true }).click();
	const paused = await sample();
	const frozen = await page.evaluate(
		(request) =>
			window.__TAURI_INTERNALS__.invoke('plugin:mapgyver-media-preview|freeze_frame', { request }),
		{ id: randomUUID(), media: retained.media, guard: paused.guard }
	);
	const coverage = await page.evaluate(async (data) => {
		const bytes = Uint8Array.from(atob(data), (character) => character.charCodeAt(0));
		const image = await createImageBitmap(new Blob([bytes]));
		const canvas = document.createElement('canvas');
		canvas.width = image.width;
		canvas.height = image.height;
		const context = canvas.getContext('2d');
		context.drawImage(image, 0, 0);
		image.close();
		const pixels = context.getImageData(0, 0, canvas.width, canvas.height).data;
		let painted = 0;
		for (let i = 0; i < pixels.length; i += 4) {
			const difference = Math.max(
				Math.abs(pixels[i] - pixels[0]),
				Math.abs(pixels[i + 1] - pixels[1]),
				Math.abs(pixels[i + 2] - pixels[2])
			);
			if (pixels[i + 3] > 200 && difference > 30) painted++;
		}
		return { width: canvas.width, height: canvas.height, painted };
	}, frozen.image);
	assert.deepEqual([coverage.width, coverage.height], [640, 360]);
	assert(coverage.painted > 100, 'Expected visible geometry in the rendered Previs frame');
	const image = Buffer.from(frozen.image, 'base64');
	await writeFile(join(root, 'replayed.png'), image);
	return {
		atNs: Number(moved.at),
		initialRotation,
		playedRotation: rotation(moved),
		carrierMovement,
		frameDigest: createHash('sha256').update(image).digest('hex'),
		paintedPixels: coverage.painted
	};
}

async function awaitPose(sample, matches) {
	const deadline = Date.now() + 15000;
	do {
		const pose = await sample();
		if (matches(pose)) return pose;
		await delay(80);
	} while (Date.now() < deadline);
	assert.fail('The saved hinge did not reach the expected playback pose');
}
