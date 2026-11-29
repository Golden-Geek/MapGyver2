import assert from 'node:assert/strict';
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { createPreviewOutputObserver } from './preview-output-observer.mjs';

const output = path.resolve('target/mapgyver-native-shader-diagnostics');
await mkdir(output, { recursive: true });
const directory = await mkdtemp(path.join(output, 'run-'));
const native = await openNativeEditor();
let token;

async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
	const value = await response.json();
	assert(response.ok, JSON.stringify(value));
	return value;
}

async function media(payload) {
	const ack = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}

try {
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'Shader',
		label: 'Shader diagnostics'
	});
	const { reference: source } = await media({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Diagnostic image'
	});
	await media({
		kind: 'ConfigureChannel',
		reference: source,
		source: { kind: 'SolidColor', rgba: [0, 1, 0, 1] }
	});
	const useFile = (name) =>
		media({
			kind: 'ConfigureChannel',
			reference,
			source: {
				kind: 'Shader',
				format: 'GLSL',
				input: { kind: 'File', file: { kind: 'absolute', path: path.join(directory, name) } },
				textures: [source.channel, null, null, null]
			}
		});
	await writeFile(
		path.join(directory, 'Declared.fs'),
		'/*{"ISFVSN":"2","INPUTS":[{"NAME":"kinect","TYPE":"image"}]}*/\n' +
			'void main() { gl_FragColor = IMG_THIS_NORM_PIXEL(kinect); }'
	);
	await writeFile(
		path.join(directory, 'Invalid.glsl'),
		'void main() { fragColor = missingDiagnosticColor; }'
	);
	await useFile('Declared.fs');
	const observer = await createPreviewOutputObserver(post, directory, native.page);
	await observer.demand(reference);
	const deadline = Date.now() + 12000;
	for (let attempt = 0; ; attempt++) {
		try {
			await observer.observePixels(`declared-isf-${attempt}`, [0, 255, 0, 255]);
			break;
		} catch (error) {
			if (error.code !== 'ERR_ASSERTION' || Date.now() > deadline) throw error;
			await delay(150);
		}
	}

	const loggerTab = native.page.getByRole('tab').filter({ hasText: /^Logger$/ });
	if (!(await loggerTab.count())) {
		const group = native.page
			.getByRole('tab')
			.filter({ hasText: /^Screen Warping/ })
			.locator('xpath=ancestor::*[contains(@class,"dv-groupview")][1]');
		await group.getByRole('button', { name: 'Add panel in this group', exact: true }).click();
		await native.page
			.getByRole('menuitem')
			.filter({ has: native.page.getByText('Logger', { exact: true }) })
			.click();
	}
	await loggerTab.click();
	const history = native.page.getByLabel('Log history', { exact: true });
	const record = (level, text) => history.locator(`.record.level-${level}`).filter({ hasText: text });
	await record('warning', /Declared\.fs.*declares ISF/).first().waitFor();
	await useFile('Missing.glsl');
	await record('warning', 'Missing.glsl').first().waitFor();
	await useFile('Invalid.glsl');
	await record('error', 'missingDiagnosticColor').first().waitFor();
	await observer.finish();
} finally {
	await native.close();
}
