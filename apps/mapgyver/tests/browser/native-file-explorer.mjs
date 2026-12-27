import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFile, mkdir, mkdtemp, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { createPreviewOutputObserver } from './preview-output-observer.mjs';
import { SHADERTOY_FIXTURE, startShaderToyFixture } from './shadertoy-catalog-fixture.mjs';

const output = path.resolve(
	process.argv.slice(2).find((arg) => !arg.startsWith('--')) ?? 'target/mapgyver-file-explorer'
);
const thumbnailsOnly = process.argv.includes('--thumbnails-only');
// Run catalog import, schema, and persistence checks without the independent Spout process.
const catalogAuthoringOnly = process.argv.includes('--catalog-authoring-only');
const onlineIsf = process.argv.includes('--online-isf');
const onlineFragCoord = process.argv.includes('--online-fragcoord');
const fixtureShaderToy = process.argv.includes('--fixture-shadertoy');
await mkdir(output, { recursive: true });
const directory = await mkdtemp(path.join(output, 'run-'));
const projectFolder = path.join(directory, 'Project');
const treeFolder = path.join(projectFolder, 'Still images');
const settingsFolder = path.join(directory, 'Settings override');
const pickedFolder = path.join(directory, 'Chosen folder');
const project = path.join(projectFolder, 'Explorer project.mapgyver');
const treeImage = path.join(treeFolder, 'Project still.png');
const scrubVideo = path.join(treeFolder, 'Scrub colors.mp4');
const animatedShader = path.join(treeFolder, 'Time preview.glsl');
const shellImage = path.join(treeFolder, 'Windows thumbnail.bmp');
const importedImage = path.join(pickedFolder, 'Projector café.png');
const shaderFolder = path.join(pickedFolder, 'Local shaders');
const shaders = [
	{
		name: 'Local Glow',
		suffix: '.GLSL',
		format: 'GLSL',
		code: 'void main() { fragColor = vec4(1.0, 0.0, 1.0, 1.0); }',
		rgba: [255, 0, 255, 255]
	},
	{
		name: 'Local Grid',
		suffix: '.fs',
		format: 'ISF',
		code: '/*{"ISFVSN":"2"}*/ void main() { gl_FragColor = vec4(0.0, 1.0, 1.0, 1.0); }',
		rgba: [0, 255, 255, 255]
	},
	{
		name: 'Local Orbit',
		suffix: '.shadertoy.json',
		format: 'ShaderToy',
		code: JSON.stringify({
			renderpass: [
				{
					type: 'image',
					code: 'void mainImage(out vec4 c, in vec2 p) { c = vec4(1.0, 1.0, 0.0, 1.0); }'
				}
			]
		}),
		rgba: [255, 255, 0, 255]
	}
];
await Promise.all(
	[treeFolder, settingsFolder, shaderFolder].map((folder) => mkdir(folder, { recursive: true }))
);
await Promise.all(
	[treeImage, importedImage].map((file) => copyFile('apps/mapgyver/icons/icon.png', file))
);
await Promise.all([
	...shaders.map(({ name, suffix, code }) =>
		writeFile(path.join(shaderFolder, name + suffix), code)
	),
	writeFile(path.join(shaderFolder, 'Project notes.txt'), 'notes'),
	writeFile(path.join(shaderFolder, 'Configuration.json'), '{}')
]);
await writeFile(animatedShader, 'void main() { fragColor = vec4(fract(iTime), 0.1, 0.2, 1.0); }');
// A format outside Golden's PNG/JPEG/WebP decoders verifies the Windows Shell result.
const bmp = Buffer.alloc(54 + 64 * 64 * 3, 0x80);
bmp.fill(0, 0, 54);
bmp.write('BM');
bmp.writeUInt32LE(bmp.length, 2);
bmp.writeUInt32LE(54, 10);
bmp.writeUInt32LE(40, 14);
bmp.writeUInt32LE(64, 18);
bmp.writeUInt32LE(64, 22);
bmp.writeUInt16LE(1, 26);
bmp.writeUInt16LE(24, 28);
await writeFile(shellImage, bmp);
const pixels = Buffer.alloc(20 * 64 * 36 * 3);
for (let frame = 0; frame < 20; frame++)
	for (let pixel = 0; pixel < 64 * 36; pixel++)
		pixels[(frame * 64 * 36 + pixel) * 3 + (frame < 10 ? 0 : 2)] = 255;
execFileSync(
	process.env.MAPGYVER_TEST_FFMPEG ?? path.resolve('target/mapgyver-ffmpeg-runtime/bin/ffmpeg.exe'),
	[
		'-loglevel',
		'error',
		'-f',
		'rawvideo',
		'-pix_fmt',
		'rgb24',
		'-video_size',
		'64x36',
		'-framerate',
		'10',
		'-i',
		'pipe:0',
		'-c:v',
		'libx264',
		'-g',
		'10',
		'-pix_fmt',
		'yuv420p',
		scrubVideo
	],
	{ input: pixels, windowsHide: true }
);

let appLog = '';
const toyServer = fixtureShaderToy ? await startShaderToyFixture() : null;
const native = await openNativeEditor({
	environment: toyServer ? { MAPGYVER_AUTOMATION_SHADERTOY_PORT: String(toyServer.port) } : {},
	onLogData: (chunk) => (appLog += chunk)
}).catch(async (error) => {
	await toyServer?.close();
	throw error;
});
const { page } = native;
const errors = [];
page.on('pageerror', (error) => errors.push(String(error)));
const observations = [];
let token,
	stage,
	failure,
	workbench,
	shaderObserver,
	isfCatalog,
	fragCoordCatalog,
	shaderToyCatalog;

async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(5000)
	});
	const value = await response.json();
	assert(response.ok, JSON.stringify(value));
	return value;
}

async function intent(body) {
	const ack = await post('/api/ui/intent', body);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

function edit(payload, namespace = 'mapgyver.media') {
	return intent({ kind: 'invokeAppOperation', namespace, operation: 'edit', payload });
}

async function wait(read, accepts, maximum = 6000) {
	const deadline = Date.now() + maximum;
	for (;;) {
		const value = await read();
		if (accepts(value)) return value;
		assert(Date.now() < deadline, `${stage}: ${JSON.stringify(value)}`);
		await delay(60);
	}
}

const explorer = page.locator('section[aria-label="File Explorer"]');
const explorerGrid = explorer.getByRole('button', { name: 'Grid view', exact: true });
const medias = page.locator('section[data-panel-id="media-manager"]');
const folderLabel = explorer.locator('[aria-label="Current folder"]');
const file = (name) => explorer.locator('[data-explorer-file]').filter({ hasText: name });

async function expectFolder(folder) {
	await wait(
		() => folderLabel.getAttribute('title'),
		(path) => path === folder
	);
}

function sample(image) {
	if (!image.complete || !image.naturalWidth) return null;
	const canvas = document.createElement('canvas');
	canvas.width = canvas.height = 1;
	const context = canvas.getContext('2d');
	context.drawImage(image, 0, 0, 1, 1);
	return [...context.getImageData(0, 0, 1, 1).data];
}

async function loadProject() {
	assert.equal((await post('/api/ui/project-load', { path: project })).path, project);
	await wait(
		() => page.locator('.project-title').textContent(),
		(text) => text?.trim().replace(/\*$/, '') === path.basename(project)
	);
}

async function exercise() {
	token = (await post('/api/ui/session', {})).token;
	stage = 'open File Explorer in a fresh Windows workbench';
	await explorer.getByText('Save the project or choose a folder.', { exact: true }).waitFor();
	const { snapshot } = await edit({ kind: 'InspectManager' }, 'mapgyver.screens');
	const screen = snapshot.screens[0];
	await edit(
		{
			kind: 'ConfigureScreen',
			screen: screen.id,
			definition: { ...screen.definition, enabled: false }
		},
		'mapgyver.screens'
	);
	assert((await post('/api/ui/project-save', { path: project })).ok);
	await loadProject();
	if (catalogAuthoringOnly) return exerciseCatalogs();
	await expectFolder(projectFolder);

	stage = 'navigate a nested folder with Outliner keys in Tree View';
	assert.equal(await explorerGrid.getAttribute('aria-pressed'), 'false');
	assert.equal(await explorerGrid.getAttribute('title'), 'Switch to grid view');
	const branch = explorer.getByRole('button', { name: 'Still images', exact: true });
	await branch.focus();
	await branch.press('ArrowRight');
	await file('Project still.png').waitFor();
	assert.equal(await branch.getAttribute('aria-expanded'), 'true');
	assert.equal(await file('Project still.png').getAttribute('data-explorer-file'), treeImage);
	const labelLeft = (row) =>
		row.locator('.name').evaluate((label) => label.getBoundingClientRect().left);
	const [folderLeft, siblingLeft, childLeft] = await Promise.all([
		labelLeft(branch),
		labelLeft(file('Explorer project.mapgyver')),
		labelLeft(file('Project still.png'))
	]);
	assert(Math.abs(folderLeft - siblingLeft) < 1, 'Sibling labels must share the same left edge');
	assert(childLeft > folderLeft, 'Only the child label should be indented');
	await page.keyboard.press('ArrowRight');
	assert(await file('Project still.png').evaluate((row) => row === document.activeElement));
	assert.match(
		await file('Project still.png')
			.locator('.entry-icon')
			.evaluate((icon) => getComputedStyle(icon).maskImage),
		/^url\(/
	);
	await explorer.screenshot({ path: path.join(directory, 'tree-view.png') });
	await page.keyboard.press('ArrowLeft');
	assert(await branch.evaluate((row) => row === document.activeElement));
	observations.push(
		'Opening a saved project uses its containing folder, with arrow keys to expand and navigate'
	);

	stage = 'browse the same subfolder in Thumbnail View and decode its PNG';
	await explorerGrid.click();
	assert.equal(await explorerGrid.getAttribute('aria-pressed'), 'true');
	assert.equal(await explorerGrid.getAttribute('title'), 'Switch to list view');
	await explorer.getByRole('button', { name: 'Still images', exact: true }).click();
	await expectFolder(treeFolder);
	const preview = file('Project still.png').locator('[data-image-thumbnail] img');
	await preview.waitFor();
	assert.equal(
		await file('Project still.png')
			.locator('.name')
			.evaluate((label) => getComputedStyle(label).textAlign),
		'start'
	);
	await wait(
		() => preview.evaluate((image) => image.naturalWidth),
		(width) => width > 0 && width <= 320
	);
	const osThumbnail = file('Windows thumbnail.bmp');
	await osThumbnail.scrollIntoViewIfNeeded();
	await osThumbnail.locator('[data-image-thumbnail] img').waitFor();
	stage = 'scrub video from start to end and release the preview on pointer exit';
	const video = file('Scrub colors.mp4').locator('[data-file-hover-kind="video"]');
	const videoImage = video.locator('img');
	await video.hover({ position: { x: 3, y: 10 } });
	await videoImage.waitFor();
	await wait(
		() => videoImage.evaluate(sample),
		(rgba) => rgba?.[0] > 200 && rgba?.[2] < 30
	);
	const held = await videoImage.getAttribute('src');
	await delay(250);
	assert.equal(await videoImage.getAttribute('src'), held, 'Hover seeks without playing');
	const videoBounds = await video.boundingBox();
	await video.hover({ position: { x: videoBounds.width - 3, y: 10 } });
	await wait(
		() => videoImage.evaluate(sample),
		(rgba) => rgba?.[2] > 200 && rgba?.[0] < 30
	);
	await folderLabel.hover();
	await videoImage.waitFor({ state: 'detached' });

	stage = 'play the time-varying shader while the file remains hovered';
	const shaderPreview = file('Time preview.glsl').locator('[data-file-hover-kind="shader"]');
	const shaderImage = shaderPreview.locator('img');
	await shaderPreview.hover();
	await shaderImage.waitFor();
	const firstShaderColor = await wait(() => shaderImage.evaluate(sample), Boolean);
	await wait(
		() => shaderImage.evaluate(sample),
		(rgba) => rgba && Math.abs(rgba[0] - firstShaderColor[0]) > 12
	);
	await folderLabel.hover();
	await shaderImage.waitFor({ state: 'detached' });

	stage = 'share the thumbnail size, filter the Media grid and use the persisted hover delay';
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Thumbnail fixture'
	});
	await edit({
		kind: 'ConfigureChannel',
		reference,
		source: { kind: 'SolidColor', rgba: [0, 1, 0, 1] }
	});
	const grid = medias.getByRole('button', { name: 'Grid view', exact: true });
	await grid.click();
	const mediaSlider = medias.getByRole('slider', { name: 'Thumbnail size', exact: true });
	const explorerSlider = explorer.getByRole('slider', { name: 'Thumbnail size', exact: true });
	await mediaSlider.focus();
	await mediaSlider.press('Home');
	assert.equal(await explorerSlider.inputValue(), '96');
	await explorerSlider.focus();
	await explorerSlider.press('ArrowRight');
	assert.equal(await mediaSlider.inputValue(), '104');
	await medias.getByRole('searchbox').fill('Thumbnail fixture');
	const tile = medias.locator('.media-grid-card').filter({ hasText: 'Thumbnail fixture' });
	await tile.locator('.media-thumbnail').waitFor();
	assert(Math.abs((await tile.boundingBox()).width - 104) < 1);
	assert(Math.abs((await file('Project still.png').boundingBox()).width - 104) < 1);
	await wait(
		() => tile.locator('.media-thumbnail').evaluate(sample),
		(rgba) => rgba?.[1] > 210
	);
	await grid.click();
	await page.getByRole('button', { name: 'Preferences', exact: true }).click();
	const delayField = page
		.locator('.parameter-inspector')
		.filter({ has: page.getByText('Media Hover Preview Delay (ms)', { exact: true }) })
		.locator('.number-field');
	assert.equal(await delayField.inputValue(), '500');
	await delayField.fill('1000');
	await delayField.press('Enter');
	await wait(
		async () => {
			const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
			return nodes.find((node) => node.decl_id === 'mapgyver_media_hover_delay_ms')?.data?.param
				?.value;
		},
		(value) => value?.Int === 1000
	);
	const row = medias.getByRole('button', { name: 'Thumbnail fixture', exact: true });
	await row.hover();
	const tooltip = medias.getByRole('tooltip');
	await delay(600);
	assert.equal(await tooltip.count(), 0);
	await tooltip.locator('img').waitFor();
	await page.keyboard.press('Escape');
	await tooltip.waitFor({ state: 'detached' });
	await medias.getByRole('searchbox').fill('');
	await edit({ kind: 'RemoveMedia', media: reference.media });
	observations.push(
		'OS thumbnails, paused video scrubbing, animated shaders, shared sizing, and configurable media hover all passed'
	);
	await explorer.screenshot({ path: path.join(directory, 'thumbnail-view.png') });
	await explorer.getByRole('navigation', { name: 'Folder path' }).getByRole('button').click();
	await expectFolder(projectFolder);
	await explorer.getByRole('button', { name: 'Still images', exact: true }).click();
	await explorer.getByRole('button', { name: 'Up one folder', exact: true }).click();
	await expectFolder(projectFolder);
	observations.push(
		'Thumbnail View displayed a decoded local image and navigated back to the project folder'
	);

	stage = 'change the File Explorer root through the typed Project Settings editor';
	await page.getByRole('button', { name: 'Project Settings', exact: true }).click();
	const field = page.getByRole('textbox', { name: 'Project Folder', exact: true });
	await field.fill(settingsFolder);
	await field.press('Enter');
	await expectFolder(settingsFolder);

	stage = 'choose a folder from the panel and save its typed value';
	await page.evaluate((folder) => {
		const endpoint = window.__TAURI_INTERNALS__.convertFileSrc('open_file_dialog', 'ipc');
		const original = window.fetch;
		window.fetch = (resource, options) => {
			if (resource === endpoint) {
				window.fetch = original;
				window.observedExplorerFolderDialog = JSON.parse(options.body);
				return Promise.resolve(
					new Response(JSON.stringify(folder), {
						headers: { 'Content-Type': 'application/json', 'Tauri-Response': 'ok' }
					})
				);
			}
			return original(resource, options);
		};
	}, pickedFolder);
	await explorer.getByRole('button', { name: 'Choose project folder', exact: true }).click();
	await expectFolder(pickedFolder);
	assert.equal(await page.evaluate(() => window.observedExplorerFolderDialog?.directory), true);
	assert((await post('/api/ui/project-save', { path: project })).ok);
	assert((await post('/api/ui/project-new', {})).ok);
	await explorer.getByText('Save the project or choose a folder.', { exact: true }).waitFor();
	await loadProject();
	await expectFolder(pickedFolder);
	observations.push(
		'The panel dispatched a directory picker and saved the returned override in the project'
	);

	stage = 'drag a real local file from File Explorer into Medias';
	await explorerGrid.click();
	assert.equal(await explorerGrid.getAttribute('aria-pressed'), 'false');
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const source = file('Projector café.png');
	await source.waitFor();
	const bounds = await medias.boundingBox();
	assert(bounds);
	await source.dragTo(medias, { targetPosition: { x: bounds.width / 2, y: bounds.height * 0.75 } });
	const imported = await wait(
		async () =>
			(await edit({ kind: 'InspectManager' })).snapshot.media.find(
				(media) => media.label === 'Projector café'
			),
		Boolean
	);
	assert.equal(imported.media_kind, 'Picture');
	assert.equal(imported.channels[0].definition.source.file.path, importedImage);
	await intent({ kind: 'undo' });
	assert(!(await edit({ kind: 'InspectManager' })).snapshot.media.length);
	observations.push(
		'Dragging an Explorer file created owned Picture Media with the exact native path and one Undo'
	);

	if (thumbnailsOnly) return;
	stage = 'browse local shader files in File Explorer';
	await explorer.getByRole('button', { name: 'Local shaders', exact: true }).click();
	await file('Configuration.json').waitFor();
	shaderObserver = await createPreviewOutputObserver(
		post,
		path.join(directory, 'shader-pixels'),
		page
	);
	let outputBinding;
	for (const [index, shader] of shaders.entries()) {
		stage = `drag and render ${shader.format} from File Explorer`;
		const nativePath = path.join(shaderFolder, shader.name + shader.suffix);
		const row = file(shader.name + shader.suffix);
		assert.equal(await row.getAttribute('data-explorer-file'), nativePath);
		await row.dragTo(medias, { targetPosition: { x: bounds.width / 2, y: bounds.height * 0.9 } });
		const readMedia = async () =>
			(await edit({ kind: 'InspectManager' })).snapshot.media.find(
				(media) => media.label === shader.name
			);
		const media = await wait(readMedia, Boolean);
		assert.equal(media.media_kind, 'Shader');
		const channel = media.channels[0];
		assert.equal(channel.definition.source.format, shader.format);
		assert.deepEqual(channel.definition.source.input.file, { kind: 'absolute', path: nativePath });
		if (index === 0) {
			await intent({ kind: 'undo' });
			assert.equal(await readMedia(), undefined);
			await intent({ kind: 'redo' });
			assert.equal((await readMedia()).channels[0].reference.channel, channel.reference.channel);
		}
		outputBinding = await shaderObserver.demand(channel.reference, outputBinding);
		await delay(750);
		await shaderObserver.observePixels(shader.format.toLowerCase(), shader.rgba);
	}
	observations.push('File Explorer rendered imported GLSL, ISF and ShaderToy files');
	stage = 'reopen the exact local shader binding';
	assert((await post('/api/ui/project-save', { path: project })).ok);
	await loadProject();
	await delay(750);
	await shaderObserver.observePixels('reopened-shader', shaders.at(-1).rgba);
	assert(!appLog.includes('[mapgyver-output] window id='));
	observations.push(
		'The imported file remained linked on project reopen. Shader import is one Undo step'
	);
	await exerciseCatalogs(outputBinding);
}

async function exerciseCatalogs(outputBinding) {
	if (!onlineIsf && !onlineFragCoord && !toyServer) return;
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const bounds = await medias.boundingBox();
	const library = page.locator('section[aria-label="Shader Library"]');
	const librarySource = library.getByRole('combobox', { name: 'Shader library source' });
	await page
		.getByRole('tab')
		.filter({ hasText: /^Shader Library$/ })
		.click();
	if (onlineIsf) {
		stage = 'browse and search the live VIDVOX ISF catalog';
		const { folder } = await edit({ kind: 'CreateFolder', parent: null, label: 'Online shaders' });
		await librarySource.selectOption('isf');
		const catalog = library.getByRole('list', { name: 'ISF catalog' });
		const solid = catalog.getByText('Solid Color', { exact: true });
		await solid.waitFor({ timeout: 30000 });
		const listed = await catalog.getByRole('listitem').count();
		assert(listed > 100);
		const search = library.getByRole('searchbox', { name: 'Search ISF shaders' });
		await search.fill('no-matching-shader-93');
		await library.getByText('No shaders found', { exact: true }).waitFor();
		await search.fill('solid color');
		await solid.waitFor();
		assert((await catalog.getByRole('listitem').count()) < listed);
		const thumbnail = catalog
			.locator('li[draggable]')
			.filter({ has: solid })
			.locator('img.catalog-thumbnail');
		await wait(
			() => thumbnail.evaluate((image) => image.naturalWidth),
			(width) => width === 320,
			20000
		);

		stage = 'drop a catalog ISF into a Media folder and verify embedded source';
		const target = medias.getByRole('button', { name: 'Online shaders', exact: true });
		await solid.dragTo(target);
		const importedIsf = async () =>
			(await edit({ kind: 'InspectManager' })).snapshot.media.find(
				(media) => media.label === 'Solid Color'
			);
		const media = await wait(importedIsf, Boolean, 15000);
		const channel = media.channels[0];
		const source = channel.definition.source;
		assert.equal(media.media_kind, 'Shader');
		assert.equal(source.format, 'ISF');
		assert.equal(source.input.kind, 'Embedded');
		assert.match(
			source.input.code,
			/https:\/\/github\.com\/Vidvox\/ISF-Files, ISF\/Solid Color\.fs/
		);
		assert.match(source.input.code, /Permission is hereby granted/);
		const graph = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
		assert(
			graph.nodes
				.find(({ uuid }) => uuid === folder)
				.children.includes(graph.nodes.find(({ uuid }) => uuid === channel.reference.media).node_id)
		);
		await intent({ kind: 'undo' });
		assert.equal(await importedIsf(), undefined);
		await intent({ kind: 'redo' });
		assert.deepEqual((await importedIsf()).channels[0], channel);

		stage = 'reopen the embedded ISF generator';
		if (shaderObserver) {
			outputBinding = await shaderObserver.demand(channel.reference, outputBinding);
			await delay(750);
			await shaderObserver.observePixels('online-isf', [255, 0, 0, 255]);
		}
		assert((await post('/api/ui/project-save', { path: project })).ok);
		await loadProject();
		assert.deepEqual((await importedIsf()).channels[0], channel);
		if (shaderObserver) {
			await delay(750);
			await shaderObserver.observePixels('reopened-online-isf', [255, 0, 0, 255]);
		}
		assert(!appLog.includes('[mapgyver-output] window id='));
		isfCatalog = { listed, imported: media.label, mode: source.input.kind, folder, undoRedo: true };
	}
	if (onlineFragCoord) {
		stage = 'browse, page and search the live FragCoord gallery';
		await librarySource.selectOption('fragcoord');
		const catalog = library.getByRole('list', { name: 'FragCoord catalog' });
		const rows = catalog.locator('li[draggable]');
		const more = catalog.getByRole('button', { name: 'Load more' });
		await more.waitFor({ timeout: 30000 });
		const firstPage = await rows.count();
		assert(firstPage > 1);
		await more.click();
		const paged = await wait(
			() => rows.count(),
			(count) => count > firstPage,
			15000
		);
		const search = library.getByRole('searchbox', { name: 'Search FragCoord shaders' });
		await search.fill('q9fx31zzxx711');
		await library.getByText('No shaders found', { exact: true }).waitFor({ timeout: 15000 });
		assert.equal(await rows.count(), 0);
		await search.fill('Neon Ghosts');
		const ghost = catalog.getByText('Neon Ghosts', { exact: true });
		await ghost.waitFor({ timeout: 15000 });

		stage = 'authorize only reusable source and drop a licensed FragCoord shader';
		await assert.rejects(
			page.evaluate(() =>
				window.__TAURI_INTERNALS__.invoke('plugin:mapgyver-shader-library|load_fragcoord', {
					id: 'gouyatcw'
				})
			),
			/no reuse license/
		);
		await ghost.dragTo(medias, { targetPosition: { x: bounds.width / 2, y: bounds.height * 0.9 } });
		const importedFragCoord = async () =>
			(await edit({ kind: 'InspectManager' })).snapshot.media.find(
				(media) => media.label === 'Neon Ghosts'
			);
		const media = await wait(importedFragCoord, Boolean, 15000);
		const channel = media.channels[0];
		const source = channel.definition.source;
		assert.equal(media.media_kind, 'Shader');
		assert.equal(source.format, 'FragCoord');
		assert.equal(source.input.kind, 'Embedded');
		assert.match(source.input.code, /https:\/\/fragcoord\.xyz\/s\/nn4e99ne by berzerkey_jo/);
		assert.match(
			source.input.code,
			/CC-BY-4\.0 \(https:\/\/creativecommons\.org\/licenses\/by\/4\.0\/\)/
		);
		await intent({ kind: 'undo' });
		assert.equal(await importedFragCoord(), undefined);
		await intent({ kind: 'redo' });
		assert.deepEqual((await importedFragCoord()).channels[0], channel);

		stage = 'reopen the embedded FragCoord shader';
		const verify = (colors) => {
			assert(colors.length > 16, `Expected a rendered pattern, got ${colors.length} colors`);
			assert(
				colors.every((rgba) => rgba[3] === 255),
				'The shader specifies opaque output'
			);
		};
		if (shaderObserver) {
			await shaderObserver.demand(channel.reference, outputBinding);
			await delay(1000);
			await shaderObserver.observePattern('online-fragcoord', verify);
		}
		assert((await post('/api/ui/project-save', { path: project })).ok);
		await loadProject();
		assert.deepEqual((await importedFragCoord()).channels[0], channel);
		if (shaderObserver) {
			await delay(1000);
			await shaderObserver.observePattern('reopened-online-fragcoord', verify);
		}
		assert(!appLog.includes('[mapgyver-output] window id='));
		fragCoordCatalog = {
			firstPage,
			paged,
			imported: media.label,
			mode: source.input.kind,
			undoRedo: true,
			unlicensedRejected: true
		};
	}
	if (toyServer) {
		stage = 'browse ShaderToy without credentials';
		await librarySource.selectOption('shadertoy');
		assert.equal(await library.getByLabel('ShaderToy app key', { exact: true }).count(), 0);

		stage = 'browse, page and search the ShaderToy archive fixture';
		const catalog = library.getByRole('list', { name: 'ShaderToy catalog' });
		const rows = catalog.locator('li[draggable]');
		const more = catalog.getByRole('button', { name: 'Load more' });
		await more.waitFor();
		assert.equal(await rows.count(), 32);
		assert.equal(
			await rows
				.filter({ hasText: SHADERTOY_FIXTURE.title })
				.getByText('fx', { exact: true })
				.count(),
			0
		);
		assert.equal(
			await rows.filter({ hasText: 'Shader ST0002' }).getByText('fx', { exact: true }).count(),
			1
		);
		await more.click();
		await wait(
			() => rows.count(),
			(count) => count === 33
		);
		const search = library.getByRole('searchbox', { name: 'Search ShaderToy shaders' });
		await search.fill('no-matching-fixture');
		await library.getByText('No shaders found', { exact: true }).waitFor();
		await search.fill(SHADERTOY_FIXTURE.query);
		const preview = rows
			.filter({ hasText: SHADERTOY_FIXTURE.title })
			.locator('img.catalog-thumbnail');
		await wait(
			() => preview.evaluate((image) => image.naturalWidth),
			(width) => width === 16
		);

		stage = 'drop the buffered ShaderToy project into Medias';
		await edit({ kind: 'CreateFolder', parent: null, label: 'ShaderToy imports' });
		const row = catalog.getByText(SHADERTOY_FIXTURE.title, { exact: true });
		await row.dragTo(medias.getByRole('button', { name: 'ShaderToy imports', exact: true }));
		const importedToy = async () =>
			(await edit({ kind: 'InspectManager' })).snapshot.media.find(
				(media) => media.label === SHADERTOY_FIXTURE.title
			);
		const media = await wait(importedToy, Boolean);
		const channel = media.channels[0];
		const source = channel.definition.source;
		assert.equal(source.format, 'ShaderToy');
		assert.equal(source.input.kind, 'Embedded');
		const code = source.input.code;
		assert.ok(code.startsWith('// @format ShaderToy\n'));
		assert.ok(
			code.includes(
				`// Source: https://www.shadertoy.com/view/${SHADERTOY_FIXTURE.id} by MapGyver Fixture`
			)
		);
		assert.ok(
			code.includes(
				`// Archive: https://github.com/GabeRundlett/shadertoy-api-shaders/blob/${SHADERTOY_FIXTURE.revision}/shaders/${SHADERTOY_FIXTURE.id}.json`
			)
		);
		assert.ok(code.includes('// Terms: https://www.shadertoy.com/terms'));
		assert.match(code, /SPDX-License-Identifier: CC0-1.0\nvec4 green\(/);
		assert.deepEqual(
			code
				.split('\n')
				.filter((line) => line.startsWith('// @shadertoy-pass '))
				.map((line) => JSON.parse(line.slice('// @shadertoy-pass '.length)).type),
			['common', 'buffer', 'image']
		);
		assert.match(code, /\nvoid mainImage[^\n]+textureLod\(iChannel0/);
		await wait(
			() => edit({ kind: 'InspectShaderUniforms', reference: channel.reference }),
			({ rows }) =>
				['pointerPosition', 'pointerOrigin', 'pointerState'].every((name) =>
					rows.some((row) => row.name === name)
				)
		);
		await intent({ kind: 'undo' });
		assert.equal(await importedToy(), undefined);
		await intent({ kind: 'redo' });
		assert.deepEqual((await importedToy()).channels[0], channel);

		stage = 'reopen the embedded ShaderToy buffer chain';
		if (shaderObserver) {
			await shaderObserver.demand(channel.reference, outputBinding);
			await delay(750);
			await shaderObserver.observePixels('shadertoy-catalog-import', [0, 255, 0, 255]);
		}
		assert((await post('/api/ui/project-save', { path: project })).ok);
		await loadProject();
		assert.deepEqual((await importedToy()).channels[0], channel);
		if (shaderObserver) {
			await delay(750);
			await shaderObserver.observePixels('reopened-shadertoy-catalog-import', [0, 255, 0, 255]);
		}
		assert(!appLog.includes('[mapgyver-output] window id='));
		assert.equal(toyServer.requests.filter(({ route }) => route === '/index.tsv').length, 1);
		assert(
			toyServer.requests.some(({ route }) => route === `/shaders/${SHADERTOY_FIXTURE.id}.json`)
		);
		assert(toyServer.requests.every(({ credentials }) => !credentials));
		shaderToyCatalog = {
			entries: 33,
			keyless: true,
			undoRedo: true,
			requests: toyServer.requests.length
		};
	}
}

try {
	await exercise();
	assert.deepEqual(errors, []);
} catch (error) {
	failure = String(error.stack ?? error);
	workbench = await page
		.evaluate(() => ({
			tabs: Array.from(document.querySelectorAll('[role=tab]'), (tab) => tab.textContent),
			visibleText: document.body.innerText.slice(0, 2000)
		}))
		.catch(() => undefined);
}

try {
	await native.close();
} catch (error) {
	failure = [failure, String(error.stack ?? error)].filter(Boolean).join('\n');
} finally {
	await toyServer?.close();
}
const result = path.join(directory, 'result.json');
await writeFile(
	result,
	JSON.stringify(
		{
			result: failure ? 'fail' : 'pass',
			stage,
			observations,
			shaderPixels: shaderObserver?.observations,
			shaderAdapter: shaderObserver?.adapter,
			isfCatalog,
			fragCoordCatalog,
			shaderToyCatalog,
			physicalWindowsOpened: appLog.split('[mapgyver-output] window id=').length - 1,
			errors,
			failure,
			workbench,
			log: failure ? native.log() : undefined
		},
		null,
		2
	)
);
assert(!failure, `${result}\n${failure}`);
console.log(result);
