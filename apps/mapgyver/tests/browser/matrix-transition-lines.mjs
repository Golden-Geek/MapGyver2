import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const directory = path.resolve(process.argv[2]);
await mkdir(directory);
const native = await openNativeEditor();
const { page } = native;
const errors = [];
const checks = [];
const samples = {};
let token, failure;
page.on('pageerror', (error) => errors.push(String(error)));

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
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
async function intent(request) {
	const ack = await post('/api/ui/intent', request);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}
const operation = async (namespace, payload) =>
	(await intent({ kind: 'invokeAppOperation', namespace, operation: 'edit', payload })).result
		.value;
const edit = (payload, namespace = 'media') => operation(`mapgyver.${namespace}`, payload);

async function linkColorPreset(column, reference) {
	const graph = async () => (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).nodes;
	const child = (nodes, parent, decl) => {
		const node = nodes.find(
			(node) => parent.children.includes(node.node_id) && node.decl_id === decl
		);
		assert(node, `Missing ${decl}`);
		return node;
	};
	const configure = (rgba) =>
		edit({ kind: 'ConfigureChannel', reference, source: { kind: 'SolidColor', rgba } });
	await configure([1, 0, 0, 1]);
	const nodes = await graph();
	const channel = nodes.find((node) => node.uuid === reference.channel);
	const color = child(nodes, child(nodes, channel, 'parameters'), 'parameters/rgba');
	const { membership } = await operation('golden.presets', {
		kind: 'addMember',
		source: color.uuid,
		destination: { kind: 'newGroup', label: 'Line test cues' }
	});
	const updated = await graph();
	const group = updated.find((node) => node.uuid === membership.group);
	const { created_node: preset } = await intent({
		kind: 'createUserItem',
		parent: child(updated, group, 'presets').node_id,
		node_type: 'preset',
		label: 'Fade color'
	});
	await operation('golden.presets', {
		kind: 'capture',
		preset: preset.uuid,
		mode: { kind: 'includeAll' }
	});
	await configure([0, 1, 0, 1]);
	const owner = nodes.find((node) => node.uuid === column);
	await intent({
		kind: 'setParam',
		node: child(nodes, child(nodes, owner, 'preset_link'), 'preset_link/preset').node_id,
		value: { Reference: { uuid: preset.uuid } },
		behaviour: 'Append'
	});
}
async function wait(read, ready, label) {
	const deadline = Date.now() + 8000;
	for (;;) {
		const value = await read();
		if (ready(value)) return value;
		assert(Date.now() < deadline, `${label}: ${JSON.stringify(value)}`);
		await delay(25);
	}
}
const input = (id, mode = 'Configured') => ({ kind: 'LaunchColumn', column: id, mode });

try {
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: 'Line Test'
	});
	await edit({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 160, height: 120 } }
	});
	const matrix = (operation) => edit({ kind: 'Matrix', media: reference.media, edit: operation });
	const sources = [];
	for (const label of ['First fill', 'Second fill', 'Third fill']) {
		const { reference: source } = await edit({
			kind: 'CreateMedia',
			media_kind: 'SolidColor',
			label
		});
		await edit({
			kind: 'ConfigureMediaResolution',
			media: source.media,
			size: { kind: 'Fixed', extent: { width: 64, height: 48 } }
		});
		sources.push(source);
	}
	await matrix({ kind: 'AddLayers', parent: null, count: 40 });
	const { snapshot } = await matrix({ kind: 'Inspect' });
	const columns = snapshot.columns.map((column) => column.id);
	assert.equal(columns.length, 3);
	const [a, b, c] = columns;
	const near = snapshot.items[0].id.id;
	const far = snapshot.items.at(-1).id.id;
	await matrix({
		kind: 'SetCells',
		assignments: [near, far].flatMap((layer) =>
			columns.map((column, index) => ({ layer, column, source: sources[index] }))
		)
	});
	for (const [column, duration_ms, curve] of [
		[b, 2200, 'Linear'],
		[c, 4400, 'Smooth']
	]) {
		await matrix({
			kind: 'ConfigureColumn',
			column,
			definition: { transition: { duration_ms, curve } }
		});
	}
	await linkColorPreset(b, sources[1]);
	const tab = (name) => page.getByRole('tab').filter({ hasText: name });
	await tab(/^Medias$/).click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: 'Line Test', exact: true })
		.click();
	await tab(/^Matrix(?::|$)/).click();
	const grid = page.locator('[data-panel-id="matrix"]').getByRole('grid');
	await grid.waitFor();
	await page.evaluate(async () => {
		const host = window.__TAURI_INTERNALS__;
		window.__matrixLineStatuses = [];
		await host.invoke('plugin:event|listen', {
			event: 'mapgyver-preview-status',
			target: { kind: 'Any' },
			handler: host.transformCallback((event) => (window.__matrixLineStatuses = event.payload))
		});
	});
	const read = (layer) =>
		grid.evaluate(
			(element, { layer, columns, reference }) => {
				const readLines = (container) => {
					const lines = { incoming: 0, outgoing: 0, anchored: true, insideCard: true };
					if (!container) return null;
					const column = container.matches('[role="columnheader"]');
					const rail = container.querySelector(column ? '.column-playback' : '.playback-rail');
					if (column && container.querySelector('.playback-rail'))
						throw new Error('Column mounted a second progress rail');
					if (!rail || getComputedStyle(rail).opacity === '0') return lines;
					const bounds = rail.getBoundingClientRect();
					const card = container.getBoundingClientRect();
					const style = getComputedStyle(container);
					let faceBottom = card.bottom - parseFloat(style.borderBottomWidth);
					if (container.matches('[role="gridcell"]')) {
						const face = getComputedStyle(container, '::before');
						const lift = face.transform === 'none' ? 0 : new DOMMatrix(face.transform).m42;
						faceBottom += lift - parseFloat(face.bottom) - parseFloat(face.borderBottomWidth);
					}
					const caption = container.querySelector('.source-label:not(:empty)');
					lines.insideCard = column
						? bounds.left >= card.left &&
							bounds.right <= card.right &&
							bounds.bottom <= faceBottom + 0.5
						: bounds.left - card.left >= parseFloat(style.borderTopLeftRadius) &&
							card.right - bounds.right >= parseFloat(style.borderTopRightRadius) &&
							bounds.bottom < faceBottom &&
							(!caption || caption.getBoundingClientRect().bottom <= bounds.top);
					for (const bar of rail.querySelectorAll('[data-matrix-weight]')) {
						const rect = bar.getBoundingClientRect();
						const side = bar.dataset.matrixWeight;
						lines[side] = bounds.width > 0 ? rect.width / bounds.width : 0;
						lines.anchored &&=
							Math.abs(side === 'incoming' ? rect.left - bounds.left : rect.right - bounds.right) <=
							0.5;
					}
					return lines;
				};
				const statuses = window.__matrixLineStatuses;
				const forMatrix = (kind) =>
					statuses.find(
						(status) =>
							status.source.kind === kind && status.source.reference.channel === reference.channel
					);
				return {
					transport: forMatrix('MatrixPlayback')?.matrix?.desired?.playback?.desired_column ?? null,
					final: forMatrix('Channel')?.matrix?.submitted?.playback?.desired_column ?? null,
					headers: columns.map((column) =>
						readLines(element.querySelector(`[role="columnheader"][data-column-id="${column}"]`))
					),
					cells: columns.map((column) =>
						readLines(
							element.querySelector(
								`[data-cell-layer="${layer}"][data-cell-column="${column}"] [role="gridcell"]`
							)
						)
					)
				};
			},
			{ layer, columns, reference }
		);
	const row = (id) => grid.locator(`[role="row"][data-row-id="${id}"]`);
	await row(near).waitFor();
	const selected = grid.locator(
		`[data-cell-layer="${near}"][data-cell-column="${a}"] [role="gridcell"]`
	);
	await selected.click();
	assert.equal(await selected.getAttribute('aria-selected'), 'true');
	assert.equal(await row(far).count(), 0, 'far row is unmounted before the transition');
	await matrix(input(a, 'Cut'));
	samples.first = await wait(
		() => read(near),
		(value) =>
			value.transport === a && value.headers[0]?.incoming > 0.98 && value.cells[0]?.incoming > 0.98,
		'initial Cut'
	);
	assert.equal(
		samples.first.final,
		null,
		'a tiled editor observes playback without submitting a Final output'
	);
	assert(samples.first.headers[0].insideCard && samples.first.cells[0].insideCard);
	checks.push('editor-only playback and a full line on a selected Cell and its Column after Cut');

	await matrix(input(b));
	samples.fade = await wait(
		() => read(near),
		(value) =>
			value.transport === b &&
			value.headers[1]?.incoming > 0.2 &&
			value.headers[1]?.incoming < 0.55,
		'running crossfade'
	);
	const [outgoing, incoming] = samples.fade.headers;
	assert(
		[outgoing, incoming, ...samples.fade.cells].every((line) => line.anchored && line.insideCard)
	);
	assert(Math.abs(outgoing.outgoing + incoming.incoming - 1) < 0.03);
	assert(Math.abs(samples.fade.cells[0].outgoing - outgoing.outgoing) < 0.03);
	assert(Math.abs(samples.fade.cells[1].incoming - incoming.incoming) < 0.03);
	checks.push(
		'one Column line with complementary Cell and Column weights during linked preset recall'
	);

	await matrix(input(c));
	samples.interrupted = await wait(
		() => read(near),
		(value) =>
			value.transport === c && value.headers[2]?.incoming > 0 && value.headers[1]?.outgoing > 0,
		'interrupted fade'
	);
	const [first, second, third] = samples.interrupted.headers;
	assert(
		first.outgoing > 0.15 &&
			first.outgoing < 0.85 &&
			second.outgoing > 0.15 &&
			second.outgoing < 0.85
	);
	assert(Math.abs(first.outgoing + second.outgoing + third.incoming - 1) < 0.03);
	assert.equal(second.incoming, 0);
	checks.push('interruption starts each outgoing line from its in-flight weight');

	await grid.evaluate((element) => (element.scrollTop = element.scrollHeight));
	await row(far).waitFor();
	assert.equal(await row(near).count(), 0);
	samples.virtual = await wait(
		() => read(far),
		(value) =>
			value.transport === c && value.cells[2]?.incoming > 0.02 && value.cells[2]?.incoming < 0.97,
		'virtual row enters mid-fade'
	);
	assert(samples.virtual.cells[2].anchored);
	assert(Math.abs(samples.virtual.cells[2].incoming - samples.virtual.headers[2].incoming) < 0.03);
	checks.push('newly mounted virtual Cell displays current progress');

	await matrix(input(a, 'Cut'));
	samples.cut = await wait(
		() => read(far),
		(value) =>
			value.transport === a &&
			value.cells[0]?.incoming > 0.98 &&
			value.headers[0]?.incoming > 0.98 &&
			value.headers.slice(1).every((line) => line.outgoing === 0 && line.incoming === 0),
		'Cut clears interrupted lines'
	);
	assert(samples.cut.cells.slice(1).every((line) => line.outgoing === 0 && line.incoming === 0));
	checks.push('Cut clears interrupted Cell contributions and fades out their Column lines');
	const { screen, surface } = await edit(
		{ kind: 'CreateScreen', label: 'Matrix line output' },
		'screens'
	);
	const { snapshot: surfaceState } = await edit(
		{ kind: 'InspectSurface', reference: surface },
		'screens'
	);
	await edit(
		{
			kind: 'ConfigureSurface',
			reference: surface,
			definition: { ...surfaceState.definition, source: reference }
		},
		'screens'
	);
	await edit(
		{
			kind: 'ConfigureScreen',
			screen,
			definition: {
				enabled: true,
				anti_aliasing: 'Raw',
				target: {
					kind: 'Spout',
					sender: `MapGyver-Matrix-Line-${randomUUID()}`,
					extent: { width: 160, height: 120 }
				}
			}
		},
		'screens'
	);
	await wait(
		() => read(far),
		(value) => value.final === a,
		'Final starts submitting'
	);
	await matrix(input(b));
	samples.submitted = await wait(
		() => read(far),
		(value) =>
			value.final === b && value.headers[1]?.incoming > 0.1 && value.headers[1]?.incoming < 0.9,
		'weights from the submitted Final plan'
	);
	assert(
		Math.abs(samples.submitted.cells[1].incoming - samples.submitted.headers[1].incoming) < 0.03
	);
	assert(samples.submitted.headers[1].insideCard && samples.submitted.cells[1].insideCard);
	samples.settled = await wait(
		() => read(far),
		(value) =>
			value.headers[1]?.incoming > 0.99 &&
			value.cells[1]?.incoming > 0.99 &&
			value.headers[0]?.outgoing < 0.01 &&
			value.cells[0]?.outgoing < 0.01,
		'natural fade completion'
	);
	checks.push(
		'the corresponding submitted Final plan drives the lines with an active Spout output'
	);

	const inspectorGroup = tab(/^Inspector(?:$|:)/).locator(
		'xpath=ancestor::*[contains(@class,"dv-groupview")][1]'
	);
	await inspectorGroup
		.getByRole('button', { name: 'Add panel in this group', exact: true })
		.click();
	await page.getByRole('menuitem', { name: 'Media', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Media', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Media Preview', exact: true }).click();
	const preview = page.locator('.media-preview-panel .native-preview');
	await wait(
		() =>
			preview.evaluate(
				(view) => view.dataset.previewInstalled === 'true' && !view.querySelector('.unavailable')
			),
		Boolean,
		'Final Media Preview is presented before the long fade'
	);
	await preview.evaluate((view) => {
		const session = view.dataset.previewSession;
		const originalRegistration = view.dataset.previewView;
		let interruptedFrames = 0;
		let firstInterruption = null;
		let frames = 0;
		let animation;
		const sample = () => {
			if (
				!view.isConnected ||
				view.dataset.previewSession !== session ||
				view.dataset.previewView !== originalRegistration ||
				view.dataset.previewState !== 'available' ||
				view.querySelector('.unavailable')
			) {
				interruptedFrames++;
				firstInterruption ??= { at: performance.now(), state: view.dataset.previewState };
			}
		};
		const captureFrame = () => {
			frames++;
			sample();
			animation = requestAnimationFrame(captureFrame);
		};
		animation = requestAnimationFrame(captureFrame);
		window.stopMatrixPreviewObservation = () => {
			cancelAnimationFrame(animation);
			return { frames, interruptedFrames, firstInterruption };
		};
	});
	await grid.getByRole('button', { name: 'Launch Column 3', exact: true }).click();
	await wait(
		() => read(far),
		(value) =>
			value.final === c && value.headers[2]?.incoming > 0.1 && value.headers[2]?.incoming < 0.9,
		'long submitted fade is running'
	);
	await wait(
		() => read(far),
		(value) =>
			value.final === c && value.headers[2]?.incoming > 0.99 && value.headers[1]?.outgoing < 0.01,
		'long submitted fade finishes'
	);
	// Observe a heartbeat after the animation ends. An expired session may only be reported
	// when the first Layout request arrives after the animation stops.
	await delay(1500);
	samples.previewContinuity = await page.evaluate(() => window.stopMatrixPreviewObservation());
	assert(samples.previewContinuity.frames > 60);
	assert.equal(
		samples.previewContinuity.interruptedFrames,
		0,
		JSON.stringify(samples.previewContinuity)
	);
	checks.push('Final Media Preview stays visible across the long B-to-C fade');
	assert.deepEqual(errors, []);
} catch (error) {
	failure = String(error.stack ?? error);
	throw error;
} finally {
	try {
		await native.close();
	} finally {
		await writeFile(
			path.join(directory, 'result.json'),
			JSON.stringify(
				{
					result: failure ? 'fail' : 'pass',
					pid: native.app.pid,
					checks,
					samples,
					errors,
					failure,
					appLog: failure ? native.log() : undefined
				},
				null,
				2
			)
		);
	}
}
console.log(JSON.stringify({ result: 'pass', checks }));
