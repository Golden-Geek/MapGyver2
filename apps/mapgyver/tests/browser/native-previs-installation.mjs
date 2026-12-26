import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { openInstalledMedia } from './installed-media.mjs';

const [profiles, output] = process.argv.slice(2);
assert(profiles && output, 'Pass the confirmed install profiles and a fresh output directory');
const directory = resolve(output);
await mkdir(directory);

const previews = {
	installed: {
		packages: ['lab.mechanisms', 'lab.sections', 'studio.previs'],
		recipe: 'Hinged panel bank · lab.mechanisms:hinged-panels'
	},
	cleaned: {
		packages: ['lab.organic-growth', 'studio.previs'],
		recipe: 'Branching stem · lab.organic-growth:branching-stem'
	}
};
const results = [];
for (const source of ['git', 'official', 'file']) {
	for (const [phase, scenario] of Object.entries(previews)) {
		const name = source + '-' + phase;
		const result = await runRecipe(name, phase, scenario);
		assert.equal(result.host, results[0]?.host ?? result.host);
		assert.equal(result.previs, results[0]?.previs ?? result.previs);
		results.push(result);
		console.log(JSON.stringify(result));
	}
}
await writeFile(join(directory, 'proof.json'), JSON.stringify(results, null, 2) + '\n');

async function runRecipe(name, phase, scenario) {
	const {
		native,
		root,
		proof,
		errors,
		session,
		intent,
		set,
		refresh,
		node,
		child,
		children,
		verifyHost
	} = await openInstalledMedia([], {
		installedProfile: resolve(profiles, name),
		outputDirectory: join(directory, name)
	});
	const { page } = native;
	try {
		await session();
		await page.getByRole('button', { name: 'Open File menu' }).waitFor();
		const { status } = await page.evaluate(() =>
			window.__TAURI_INTERNALS__.invoke('manage_extensions', { request: { kind: 'status' } })
		);
		assert.deepEqual(Object.keys(status.active).sort(), scenario.packages);
		for (const id of scenario.packages) {
			assert.equal(status.active[id].selection.digest, status.locked[id].digest);
		}
		const { reference } = await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: {
				kind: 'CreateMediaByType',
				media_type: 'blueprint::extensions::studio.previs:source',
				label: name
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
		await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
		await page
			.locator(`section[data-panel-id="media-manager"] [data-tree-node-id="${media().node_id}"]`)
			.first()
			.getByRole('button', { name: 'Open Scene tools' })
			.click();
		const title = 'Compose with providers';
		await page.getByRole('button', { name: title, exact: true }).click();
		const dialog = page.getByRole('dialog', { name: title, exact: true });
		const recipes = dialog.getByRole('region', { name: 'Recipes', exact: true });
		await recipes.getByRole('button', { name: 'Add recipes', exact: true }).click();
		await recipes.locator('.pick select').selectOption({ label: scenario.recipe });
		await recipes
			.getByRole('group', { name: 'Position (m)', exact: true })
			.getByLabel('Z', { exact: true })
			.fill('4');
		if (phase === 'installed') {
			await recipes
				.locator('label')
				.filter({ hasText: 'Section provider' })
				.getByRole('combobox')
				.selectOption({ label: 'Tall folded section' });
		} else {
			await recipes.getByLabel('Branches', { exact: true }).fill('1');
		}
		await dialog.getByRole('button', { name: 'Preview', exact: true }).click();
		const apply = dialog.getByRole('button', { name: 'Apply changes', exact: true });
		await apply.or(dialog.getByRole('alert')).first().waitFor({ timeout: 45000 });
		assert((await apply.isVisible()) && (await apply.isEnabled()), await dialog.innerText());
		if (phase === 'installed') {
			await dialog.getByText('Source and resource estimates', { exact: true }).click();
			await dialog.getByText('lab.sections:tall', { exact: false }).first().waitFor();
		}
		await apply.click();
		await dialog.waitFor({ state: 'hidden' });
		await refresh();
		const surfaces = children(child(settings(), 'surfaces'));
		const joints = children(child(settings(), 'joints'));
		assert.equal(joints.length, 1);
		let section;
		if (phase === 'installed') {
			assert.equal(surfaces.length, 1);
			section = child(surfaces[0], 'dimensions').data.param.value.Vec3;
			assert.deepEqual(section, [1.5, 2.25, 0.03]);
		} else {
			assert.equal(surfaces.length, 4);
			assert(child(joints[0], 'key').data.param.value.Str.endsWith('/branch-1-joint'));
		}
		assert.deepEqual(errors, []);
		await verifyHost();
		return {
			name,
			host: proof.host,
			previs: status.locked['studio.previs'].digest,
			packages: scenario.packages,
			surfaceCount: surfaces.length,
			jointCount: joints.length,
			section
		};
	} catch (error) {
		await page.screenshot({ path: join(root, 'failed.png') }).catch(() => {});
		await writeFile(join(root, 'failure.log'), errors.join('\n') + '\n' + native.log());
		throw error;
	} finally {
		await native.close();
	}
}
