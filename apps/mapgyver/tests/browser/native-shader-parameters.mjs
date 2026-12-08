import { CHANNELS } from './channels-inspector.mjs';
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';
import { openNativeEditor } from './native-editor.mjs';

const shader = (name, label) => `/*{"INPUTS":[
	{"NAME":"threshold","LABEL":"Kinect threshold","TYPE":"float","DEFAULT":0.25,"MIN":0,"MAX":1},
	{"NAME":"${name}","LABEL":"${label}","TYPE":"float","DEFAULT":0.5}
]}*/
void main() { gl_FragColor = vec4(threshold, ${name}, 0.0, 1.0); }`;
const native = await openNativeEditor({ development: process.argv.includes('--dev') });
try {
	const shaderFile = path.join(native.directory, 'Inputs.fs');
	const replacementFile = path.join(native.directory, 'Replacement.fs');
	await writeFile(shaderFile, shader('pulseRate', 'Pulse rate'));
	await writeFile(replacementFile, shader('tintLevel', 'Tint level'));
	const { page } = native;
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	await manager
		.locator('.manager-list-header')
		.getByRole('button', { name: 'Add child item' })
		.click();
	await page.getByRole('menuitem', { name: 'Shader', exact: true }).click();
	await manager.getByRole('button', { name: 'Shader', exact: true }).click();
	const channel = page.locator(CHANNELS);
	const field = (label, owner = channel) =>
		owner.locator('.parameter-inspector').filter({ has: page.getByText(label, { exact: true }) });
	await field('Format').locator('select').selectOption('ISF');
	await field('Source').locator('select').selectOption('File');
	const file = field('Shader File').locator('input[type="text"]');
	await file.fill(shaderFile);
	await file.press('Enter');
	assert.equal(await page.locator('[data-panel-id="shader-editor"]').isVisible(), false);

	const discovery = channel.locator('details.uniforms');
	await discovery.getByRole('button', { name: 'Add All', exact: true }).click();
	await discovery.getByRole('button', { name: 'Remove Pulse rate', exact: true }).click();
	await discovery.getByRole('button', { name: 'Add uniform pulseRate', exact: true }).waitFor();
	await discovery.getByRole('button', { name: 'Clear All', exact: true }).click();
	const label = channel.getByText('Shader Parameters', { exact: true });
	await label.waitFor({ state: 'hidden' });
	await discovery.getByRole('button', { name: 'Add All', exact: true }).click();
	const folder = label.locator(
		'xpath=ancestor::div[contains(concat(" ", normalize-space(@class), " "), " node-inspector ")][1]'
	);
	const title = folder.locator(':scope > .node-header > .node-title');
	if ((await title.getAttribute('aria-checked')) === 'false') await title.press('Enter');
	const gain = field('Kinect threshold', folder).locator('input.number-field');
	assert.equal(Number(await gain.inputValue()), 0.25);
	await gain.fill('0.75');
	await gain.press('Enter');
	await writeFile(shaderFile, shader('haloWidth', 'Halo width'));
	await discovery.getByRole('button', { name: 'Add uniform haloWidth', exact: true }).click();
	assert.equal(
		Number(await field('Halo width', folder).locator('input.number-field').inputValue()),
		0.5
	);
	assert.equal(Number(await gain.inputValue()), 0.75);

	await file.fill(replacementFile);
	await file.press('Enter');
	await discovery.getByRole('button', { name: 'Add uniform threshold', exact: true }).waitFor();
	await label.waitFor({ state: 'hidden' });
	await discovery.getByRole('button', { name: 'Add All', exact: true }).click();
	if ((await title.getAttribute('aria-checked')) === 'false') await title.press('Enter');
	assert.equal(Number(await gain.inputValue()), 0.25);

	await field('Source').locator('select').selectOption('Embedded');
	await label.waitFor({ state: 'hidden' });
	const code = field('Shader Code').locator('textarea');
	await code.fill(shader('tintLevel', 'Tint level'));
	await code.press('Control+Enter');
	await discovery.getByRole('button', { name: 'Add uniform tintLevel', exact: true }).click();
	if ((await title.getAttribute('aria-checked')) === 'false') await title.press('Enter');
	assert.equal(
		Number(await field('Tint level', folder).locator('input.number-field').inputValue()),
		0.5
	);
	await code.fill(shader('tintLevel', 'New tint level'));
	await code.press('Control+Enter');
	await discovery.getByRole('button', { name: 'Add uniform tintLevel', exact: true }).waitFor();
	await label.waitFor({ state: 'hidden' });
	console.log(
		'Shader inputs support individual removal, clearing and source replacement in the Inspector.'
	);
} finally {
	await native.close();
}
