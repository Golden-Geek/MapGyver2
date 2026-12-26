import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { mkdir, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInstalledMedia } from './installed-media.mjs';

const [output, publisher, providerDirectory] = process.argv.slice(2);
assert(
	output && publisher && providerDirectory,
	'Supply an evidence directory, Previs archive and provider directory'
);
const packages = [
	{ name: 'previs', packageId: 'studio.previs', archive: resolve(publisher) },
	...['mechanisms', 'sections', 'organic-growth', 'safe-frame', 'joint-motion'].map((name) => ({
		name,
		packageId: 'lab.' + name,
		archive: resolve(providerDirectory, name + '.golden-extension')
	}))
];
const root = resolve(output);
await mkdir(root);
const publisherId = packages[0].packageId;
const standalone = await openInstalledMedia(packages.slice(0, 1), {
	outputDirectory: join(root, 'publisher')
});
const publisherDigest = standalone.proof.archives[publisherId];
const phases = [];
try {
	await standalone.native.page.getByRole('button', { name: 'Open File menu' }).waitFor();
	phases.push(await observeInstallation(standalone, 'publisher only', [publisherId]));
} finally {
	await standalone.native.close();
}

const providerEditor = await openInstalledMedia(packages.slice(1), {
	installedProfile: extensionStore(standalone),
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
proof.archives[publisherId] = publisherDigest;
proof.phases = phases;
const { page } = native;
let retainedProject;

try {
	await session();
	await page.getByRole('button', { name: 'Open File menu' }).click();
	await page.getByRole('menuitem', { name: /Manage Extensions/ }).click();
	const manager = page.getByRole('dialog', { name: 'Extensions', exact: true });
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
	await open('Open Scene tools');

	const title = 'Compose with providers';
	await page.getByRole('button', { name: title, exact: true }).click();
	const dialog = page.getByRole('dialog', { name: title, exact: true });
	const recipes = dialog.getByRole('region', { name: 'Recipes', exact: true });
	await recipes.getByRole('button', { name: 'Add recipes', exact: true }).click();
	const provider = (index) => recipes.locator('.pick select').nth(index);
	await provider(0).selectOption({ label: 'Hinged panel bank · lab.mechanisms:hinged-panels' });
	await recipes.getByRole('button', { name: 'Add recipes', exact: true }).click();
	await provider(1).selectOption({ label: 'Branching stem · lab.organic-growth:branching-stem' });
	await recipes.getByLabel('Panel count', { exact: true }).fill('2');
	await recipes
		.locator('label')
		.filter({ has: page.getByText('Section provider', { exact: true }) })
		.getByRole('combobox')
		.selectOption({ label: 'Tall folded section' });
	await recipes.getByLabel('Branches', { exact: true }).fill('2');
	for (const [index, x] of [5, -2].entries()) {
		const placement = recipes.getByRole('group', { name: 'Position (m)', exact: true }).nth(index);
		await placement.getByLabel('X', { exact: true }).fill(String(x));
		await placement.getByLabel('Z', { exact: true }).fill('4');
	}
	const checks = dialog.getByRole('region', { name: 'Checks', exact: true });
	const motion = dialog.getByRole('region', { name: 'Motion', exact: true });
	await motion.getByRole('button', { name: 'Add motion', exact: true }).click();
	await checks.getByRole('button', { name: 'Add checks', exact: true }).click();
	await dialog.getByRole('button', { name: 'Preview', exact: true }).click();
	const apply = dialog.getByRole('button', { name: 'Apply changes', exact: true });
	const alert = page.getByRole('alert').filter({ hasText: /./ });
	await apply.or(alert).first().waitFor({ timeout: 45000 });
	if (!(await apply.isVisible()) || !(await apply.isEnabled())) {
		const { status } = await page.evaluate(() =>
			window.__TAURI_INTERNALS__.invoke('manage_extensions', { request: { kind: 'status' } })
		);
		await writeFile(join(root, 'extension-status.json'), JSON.stringify(status, null, 2));
		assert.fail(
			(await alert.allTextContents()).join('\n') || (await dialog.allTextContents()).join('\n')
		);
	}
	const diagnostic = dialog
		.getByText('Sampled bounds cross the safe frame.', { exact: false })
		.first();
	await diagnostic.waitFor();
	const warning = await diagnostic.innerText();
	await dialog.getByText('Source and resource estimates', { exact: true }).click();
	await dialog.getByText('lab.sections:tall', { exact: false }).first().waitFor();
	await apply.click();
	await dialog.waitFor({ state: 'hidden' });
	await refresh();

	const rows = (name) => children(child(settings(), name));
	const key = (row) => child(row, 'key').data.param.value.Str;
	const member = (name, suffix) => {
		const found = rows(name).filter((row) => key(row).endsWith('/' + suffix));
		assert.equal(found.length, 1, `Expected one ${name} row with key ${suffix}`);
		return found[0];
	};
	const hinge = member('joints', 'hinge-2');
	const branch = member('joints', 'branch-2-joint');
	assert.equal(
		child(hinge, 'child').data.param.value.Reference.uuid,
		member('entities', 'pin-2').uuid
	);
	assert.equal(
		child(branch, 'child').data.param.value.Reference.uuid,
		member('entities', 'branch-2').uuid
	);
	assert.equal(
		child(member('sockets', 'branch-2-tip'), 'owner').data.param.value.Reference.uuid,
		member('entities', 'branch-2-shoot').uuid
	);
	const face = member('surfaces', 'face-1');
	const dimensions = child(face, 'dimensions').data.param.value.Vec3;
	assert.deepEqual(dimensions, [1.5, 2.25, 0.03]);
	assert.equal(rows('entities').length, 12);
	assert.equal(rows('joints').length, 4);
	assert.equal(rows('surfaces').length, 8);
	const clips = children(child(media(), 'timeline'))
		.filter(({ node_type }) => node_type === 'golden.timeline.clips')
		.flatMap(children)
		.filter(({ node_type }) => node_type === 'golden.timeline.clip');
	const tracks = clips.flatMap((clip) =>
		children(child(child(clip, 'extension_settings'), 'tracks'))
	);
	assert.equal(tracks.length, 8);
	assert.deepEqual(
		new Set(tracks.map((track) => child(track, 'target').data.param.value.Reference.uuid)),
		new Set([member('entities', 'pin-1').uuid, member('entities', 'pin-2').uuid])
	);
	proof.cases.push({
		installed: packages.map(({ packageId }) => packageId),
		selectedProfile: dimensions,
		typedRows: { entities: 12, joints: 4, surfaces: 8, tracks: 8 },
		warning
	});

	const saved = join(root, 'Independent providers.mapgyver');
	assert((await post('project-save', { path: saved })).ok);
	await post('project-new', {});
	assert.equal((await post('project-load', { path: saved })).path, saved);
	await refresh();
	await open('Open 3D Editor');
	await open('Open Scene tools');
	const pin = member('entities', 'pin-1').uuid;
	await page
		.locator('[data-panel-id="scene-editor"]')
		.locator(`[role="treeitem"][data-tree-node-id="${node(pin).node_id}"] .outliner-item-label`)
		.click();
	const rebuildTitle = 'Rebuild generated assembly';
	const rebuild = page.getByRole('dialog', { name: rebuildTitle, exact: true });
	const offerRebuild = async (width, available) => {
		await page.getByRole('button', { name: rebuildTitle, exact: true }).click();
		await rebuild.getByRole('button', { name: 'Add recipe', exact: true }).click();
		if (available)
			await rebuild
				.locator('option')
				.filter({ hasText: 'Tall folded section (saved)' })
				.waitFor({ state: 'attached' });
		await rebuild.getByLabel('Panel width (m)', { exact: true }).fill(String(width));
		await rebuild.getByRole('button', { name: 'Preview', exact: true }).click();
		const result = rebuild.getByRole('button', { name: 'Apply changes', exact: true });
		await result.waitFor({ timeout: 45000 });
		assert.equal(await result.isEnabled(), available, await rebuild.innerText());
		return result;
	};
	const regenerate = await offerRebuild(2, true);
	await regenerate.click();
	await rebuild.waitFor({ state: 'hidden' });
	await refresh();
	assert.equal(member('surfaces', 'face-1').uuid, face.uuid);
	const rebuiltDimensions = child(node(face.uuid), 'dimensions').data.param.value.Vec3;
	assert.deepEqual(rebuiltDimensions, [2, 3, 0.04]);
	phases.push(
		await observeInstallation(
			providerEditor,
			'scene composed and rebuilt',
			packages.map(({ packageId }) => packageId)
		)
	);
	const retained = sceneRows(providerEditor, reference.media);
	const active = new Set(packages.map(({ packageId }) => packageId));
	const retired = await applyManagementPlan(page, { kind: 'disable', package: 'lab.sections' });
	active.delete('lab.sections');
	assert.deepEqual(Object.keys(retired.status.active).sort(), [...active].sort());
	phases.push(
		await observeInstallation(providerEditor, 'section provider unavailable', [...active])
	);
	await offerRebuild(3, false);
	const missing = rebuild.getByText(
		'Section provider changed or is unavailable. Select it again.',
		{ exact: true }
	);
	await missing.first().waitFor();
	await rebuild.getByRole('button', { name: 'Discard', exact: true }).click();
	await refresh();
	assert.deepEqual(sceneRows(providerEditor, reference.media), retained);
	for (const name of ['sections', 'mechanisms', 'organic-growth', 'joint-motion', 'safe-frame']) {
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
		pin
	};
	proof.cases.push({
		reopenedProfile: rebuiltDimensions,
		missingProfileBlocksRebuild: true,
		removedProviders: 5
	});
	assert.deepEqual(errors, []);
	await verifyHost();
} catch (error) {
	await page.screenshot({ path: join(root, 'failed.png') }).catch(() => {});
	await writeFile(join(root, 'failure.log'), errors.join('\n') + '\n' + native.log());
	throw error;
} finally {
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
	assert.equal(editor.proof.host, standalone.proof.host);
	const { status } = await manage(editor.native.page, { kind: 'status' });
	assert.deepEqual(Object.keys(status.active).sort(), [...expected].sort());
	for (const id of expected) {
		const digest = id === publisherId ? publisherDigest : editor.proof.archives[id];
		assert.equal(status.active[id].selection.digest, digest);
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
	// Declared fields are reconstructed from the schema. Authored rows and keys retain their UUIDs.
	const snapshot = (row) => ({
		uuid: row.decl_id ? undefined : row.uuid,
		declaration: row.decl_id,
		type: row.node_type,
		label: row.meta.label,
		enabled: row.meta.enabled,
		value: row.data?.param?.value,
		children: children(row).map(snapshot)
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
		.getByRole('button', { name: 'Open 3D Editor', exact: true })
		.click();
	const scene = page.locator('[data-panel-id="scene-editor"]');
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
	await scene.getByRole('button', { name: 'Play scene', exact: true }).click();
	const moved = await awaitPose(sample, (pose) => {
		const current = rotation(pose);
		const similarity = Math.abs(
			initialRotation.reduce((dot, item, i) => dot + item * current[i], 0)
		);
		return Number(pose.at) >= 300e6 && similarity < 0.999;
	});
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
