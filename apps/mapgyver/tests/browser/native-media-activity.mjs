import assert from 'node:assert/strict';
import { openNativeEditor } from './native-editor.mjs';

const native = await openNativeEditor();
const { page } = native;
const errors = [];
page.on('pageerror', (error) => errors.push(error.message));
let token;

async function post(route, body) {
	const response = await fetch(`${native.base}/api/ui/${route}`, {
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

const tab = (id) => page.locator(`.gc-dv-tab[data-content-panel-id="${id}"]`);
const manager = page.getByRole('region', { name: 'Medias', exact: true });
const label = (name) => manager.getByRole('button', { name, exact: true });
const row = (name) =>
	manager
		.locator('.outliner-item-content')
		.filter({ has: page.getByRole('button', { name, exact: true }) });
const live = (name) => row(name).getByRole('img', { name: 'Live', exact: true });
const open = (name) => row(name).getByRole('button', { name: 'Open Composition' });
const aligned = (a, b) => assert(Math.abs(a.x - b.x) < 0.5, `${a.x} must align with ${b.x}`);

try {
	token = (await post('session', {})).token;
	for (const [label, media_kind] of [
		['First Composition', 'Composition'],
		['Idle Composition', 'Composition'],
		['Solid without editor', 'SolidColor']
	]) {
		const result = await post('intent', {
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: { kind: 'CreateMedia', label, media_kind }
		});
		assert(result.success, JSON.stringify(result));
	}
	await tab('media-manager').click();
	await tab('media-preview').click();
	await label('First Composition').waitFor();
	const openBefore = await open('First Composition').boundingBox();
	assert(openBefore);
	await label('First Composition').click();
	await live('First Composition').waitFor();
	await live('Idle Composition').waitFor({ state: 'detached' });
	const firstLive = await live('First Composition').boundingBox();
	const openWhenLive = await open('First Composition').boundingBox();
	assert(firstLive && openWhenLive);
	assert(firstLive.x + firstLive.width < openWhenLive.x);
	aligned(openBefore, openWhenLive);
	aligned(openWhenLive, await open('Idle Composition').boundingBox());

	await label('Solid without editor').click();
	await live('Solid without editor').waitFor();
	await live('First Composition').waitFor({ state: 'detached' });
	aligned(firstLive, await live('Solid without editor').boundingBox());
	aligned(openBefore, await open('First Composition').boundingBox());
	assert.equal(await row('Solid without editor').locator('.media-tree-open-editor').count(), 0);
	await tab('screen-warp').click();
	await live('Solid without editor').waitFor({ state: 'detached' });
	assert.deepEqual(errors, []);
	console.log('Live badges follow Media Preview demand and align with or without an editor.');
} finally {
	await native.close();
}
