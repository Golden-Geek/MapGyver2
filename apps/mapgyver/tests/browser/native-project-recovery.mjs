import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { openNativeEditor } from './native-editor.mjs';

const { page, base, directory, close, log } = await openNativeEditor({
	development: process.argv.includes('--dev')
});
const pageErrors = [];
page.on('pageerror', (error) => pageErrors.push(String(error)));
let token;
async function post(operation, body) {
	const response = await fetch(`${base}/api/ui/${operation}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
	const result = await response.json();
	assert(response.ok, `${operation}: ${JSON.stringify(result)}`);
	return result;
}

const menu = page.getByRole('button', { name: 'Open File menu' });
const recent = page.getByRole('menuitem', { name: 'Open Recent...', exact: true });
const warning = page.getByRole('dialog', { name: 'Project opened with warnings' });
const projectTitle = page.locator('.project-title');
const snapshot = () => post('snapshot', { scope: 'wholeGraph' });
const project = path.join(directory, 'Incomplete.mapgyver');
const skippedType = 'mapgyver.particle.scene.unavailable';
const lightUuid = randomUUID();
const skippedIntensityUuid = randomUUID();

async function openRecentProject() {
	await page.locator('.gc-loading-overlay').waitFor({ state: 'detached' });
	await menu.click();
	await recent.click();
	await page
		.getByRole('menuitem')
		.and(page.getByTitle(project, { exact: true }))
		.click();
	await warning.waitFor();
	const details = await warning.getByRole('alert').innerText();
	assert.match(details, /mapgyver\.particle\.scene\.unavailable/);
	assert.match(details, /Volumetric Intensity.*removed during project rebuild/);
	const graph = await snapshot();
	assert.equal(graph.project_file.current_path, project);
	assert(graph.nodes.some(({ node_type }) => node_type === 'mapgyver.media'));
	assert(graph.nodes.some(({ node_type }) => node_type === 'mapgyver.particle.scene'));
	assert(graph.nodes.some(({ uuid }) => uuid === lightUuid));
	assert(!graph.nodes.some(({ uuid }) => uuid === skippedIntensityUuid));
	assert(!graph.nodes.some(({ node_type }) => node_type === skippedType));
}

try {
	token = (await post('session', {})).token;
	const fixture = path.resolve('apps/mapgyver/tests/fixtures/particle-phase3.mapgyver');
	const document = JSON.parse(await readFile(fixture, 'utf8'));
	const manager = document.root.children.find(({ type }) => type === 'mapgyver.media.manager');
	const media = manager.children.find(({ type }) => type === 'mapgyver.media');
	const scene = media.children.find(({ type }) => type === 'mapgyver.particle.scene');
	scene.children = [
		{
			type: 'mapgyver.particle.light',
			uuid: lightUuid,
			user_role: 'itemRoot',
			meta: { decl_id: 'light', label: 'Directional light' },
			children: [
				{
					type: 'float',
					uuid: skippedIntensityUuid,
					meta: { decl_id: 'volumetric_intensity', label: 'Volumetric Intensity' },
					data: { value: { Float: 0 } }
				}
			]
		}
	];
	document.root.children.push({
		type: skippedType,
		uuid: randomUUID(),
		meta: { label: 'Unreadable particle scene' },
		children: [{ type: 'folder', uuid: randomUUID(), meta: { label: 'Skipped child' } }]
	});
	const original = JSON.stringify(document);
	await writeFile(project, original);
	await menu.waitFor({ timeout: 30_000 });
	await page.evaluate((file) => {
		localStorage.setItem(
			'golden_ui.mapgyver.recent-projects.v1',
			JSON.stringify({ version: 1, payload: [file] })
		);
	}, project);
	await page.reload();

	await openRecentProject();
	await warning.getByRole('button', { name: 'Keep Recovered Project' }).click();
	await warning.waitFor({ state: 'hidden' });
	await projectTitle.getByText('Incomplete.mapgyver', { exact: true }).waitFor();
	assert.equal(await readFile(project, 'utf8'), original);

	await page.locator('.gc-loading-overlay').waitFor({ state: 'detached' });
	await menu.click();
	await page
		.getByRole('menuitem')
		.filter({ has: page.getByText('Save', { exact: true }) })
		.click();
	const overwrite = page.getByRole('dialog', { name: 'Overwrite the original project?' });
	await overwrite.getByRole('button', { name: 'Cancel' }).click();
	assert.equal(await readFile(project, 'utf8'), original);

	await openRecentProject();
	await warning.getByRole('button', { name: 'Discard and Open New' }).click();
	await projectTitle.getByText('Untitled', { exact: true }).waitFor();
	const after = await snapshot();
	assert.equal(after.project_file.current_path ?? null, null);
	assert(!after.nodes.some(({ node_type }) => node_type === 'mapgyver.media'));
	assert.equal(await readFile(project, 'utf8'), original);
	assert.deepEqual(pageErrors, []);
	console.log(
		'Project recovery preserved supported content and the original file on both choices.'
	);
} catch (error) {
	console.error(page.url(), pageErrors, log().slice(-5000));
	throw error;
} finally {
	await close();
}
