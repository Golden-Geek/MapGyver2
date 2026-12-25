import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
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
const {
	native,
	proof,
	root,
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
} = await openInstalledMedia(packages);
const { page } = native;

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
	const controlPackage = (request) =>
		page.evaluate(
			(request) => window.__TAURI_INTERNALS__.invoke('manage_extensions', { request }),
			request
		);
	const disable = await controlPackage({ kind: 'disable', package: 'lab.sections' });
	assert.equal(disable.kind, 'plan');
	const retired = await controlPackage({
		kind: 'commitPlan',
		plan: disable.review.plan,
		approvals: [],
		native: []
	});
	assert.equal(retired.kind, 'status');
	assert(retired.status.active['lab.mechanisms']);
	await offerRebuild(3, false);
	const missing = rebuild.getByText(
		'Section provider changed or is unavailable. Select it again.',
		{ exact: true }
	);
	await missing.first().waitFor();
	await refresh();
	assert.deepEqual(child(node(face.uuid), 'dimensions').data.param.value.Vec3, rebuiltDimensions);
	proof.cases.push({ reopenedProfile: rebuiltDimensions, missingProfileBlocksRebuild: true });
	assert.deepEqual(errors, []);
	await verifyHost();
	await writeFile(join(root, 'proof.json'), JSON.stringify(proof, null, 2) + '\n');
	console.log(JSON.stringify(proof));
} catch (error) {
	await page.screenshot({ path: join(root, 'failed.png') }).catch(() => {});
	await writeFile(join(root, 'failure.log'), errors.join('\n') + '\n' + native.log());
	throw error;
} finally {
	await native.close();
}
