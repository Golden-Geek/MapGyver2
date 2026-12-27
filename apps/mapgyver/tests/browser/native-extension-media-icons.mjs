import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { openInstalledMedia } from './installed-media.mjs';

const pointCloud = process.env.MAPGYVER_TEST_POINT_CLOUD_ARCHIVE;
const cases = [
	{
		name: 'slime',
		label: 'Slime',
		category: 'Generators',
		archive: 'extensions/slime/dist/Slime-1.1.1.golden-extension',
		icon: 'extensions/slime/assets/icon.png'
	},
	{
		name: 'point-cloud',
		label: 'Point Cloud',
		category: 'Inputs',
		archive: pointCloud ?? 'extensions/point-cloud/dist/PointCloud-0.4.0.golden-extension',
		icon: pointCloud ? 'extensions/point-cloud/assets/icon.png' : null
	}
];

const { native, root, session, post, errors, verifyHost } = await openInstalledMedia(cases);
const { page } = native;
const manager = page.locator('section[data-panel-id="media-manager"]');
const menuItem = (name) => page.getByRole('menuitem', { name, exact: true });
const rowIcon = (label) =>
	manager
		.locator('.outliner-item-content')
		.filter({ has: page.getByRole('button', { name: label, exact: true }) })
		.locator('img.outliner-item-icon');
const loadedIcon = (image) =>
	image.evaluate(async (element) => {
		await element.decode();
		return element.currentSrc;
	});

try {
	await session();
	await page.locator('.gc-dv-tab[data-panel-type="mediaManager"]').first().click();
	const icons = new Map();
	for (const { label, category, icon } of cases) {
		await manager.getByRole('button', { name: 'Add child item', exact: true }).click();
		await menuItem(category).hover();
		const option = menuItem(label);
		const source = await loadedIcon(option.locator('img'));
		if (icon) {
			assert.equal(source, `data:image/png;base64,${(await readFile(icon)).toString('base64')}`);
		} else {
			assert.match(source, /^data:image\/svg\+xml;base64,/);
		}
		await option.click();
		assert.equal(await loadedIcon(rowIcon(label)), source, label);
		icons.set(label, source);
	}
	assert.equal(new Set(icons.values()).size, cases.length);

	const pathToProject = path.join(root, 'extension-icons.mapgyver');
	assert((await post('project-save', { path: pathToProject })).ok);
	const project = await readFile(pathToProject, 'utf8');
	for (const source of icons.values()) assert(!project.includes(source));
	assert((await post('project-new', {})).ok);
	await rowIcon(cases[0].label).waitFor({ state: 'detached' });
	assert((await post('project-load', { path: pathToProject })).ok);
	for (const [label, source] of icons)
		assert.equal(await loadedIcon(rowIcon(label)), source, label);
	await verifyHost();
	assert.deepEqual(errors, []);
	console.log('Verified extension Add Media and node icons before and after reopening.');
} finally {
	await native.close();
}
