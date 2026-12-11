// Verify the desktop's composited Media Preview pixels using Windows Graphics Capture.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { setTimeout as delay } from 'node:timers/promises';
import { particleChild } from '../particle-graph.mjs';
import { ownedWindowHandle } from './capture-alignment.mjs';
import { contentLock } from './content-lock.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { windowCaptureSource } from './native-latency.mjs';

const run = promisify(execFile);
const native = await openNativeEditor();
const { page } = native;
let token;

async function post(route, body) {
	const response = await fetch(native.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: 'Bearer ' + token } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	if (!response.ok) assert.fail(route + ': ' + (await response.text()));
	return response.json();
}

async function intent(value) {
	const ack = await post('intent', value);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}

async function edit(namespace, payload) {
	const ack = await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.' + namespace,
		operation: 'edit',
		payload
	});
	return ack.result.value;
}

const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const child = (nodes, parent, decl) =>
	nodes.find((node) => parent.children.includes(node.node_id) && node.decl_id === decl);
const set = (node, value) =>
	intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
const addEffect = (parent, name) =>
	intent({ kind: 'createUserItem', parent, node_type: 'mapgyver.media.fx.' + name });
const dockTab = (id) => page.locator('.gc-dv-tab[data-content-panel-id="' + id + '"]');
const tab = (id) => dockTab(id).click();
const gray = ([r, g, b]) => Math.max(r, g, b) - Math.min(r, g, b) <= 3;

try {
	token = (await post('session', {})).token;
	const { reference } = await edit('media', {
		kind: 'CreateMedia',
		media_kind: 'ParticleSystem',
		label: 'Threshold source'
	});
	await edit('media', {
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 320, height: 180 } }
	});
	const [screen] = (await edit('screens', { kind: 'InspectManager' })).snapshot.screens;
	for (const { reference: surface, definition } of screen.surfaces) {
		if (definition.source?.media === reference.media) {
			await edit('screens', {
				kind: 'ConfigureSurface',
				reference: surface,
				definition: { ...definition, source: null }
			});
		}
	}
	const { reference: surface } = await edit('screens', {
		kind: 'AddSurface',
		screen: screen.id,
		label: 'Threshold surface'
	});
	const { snapshot } = await edit('screens', { kind: 'InspectSurface', reference: surface });
	const assign = (source) =>
		edit('screens', {
			kind: 'ConfigureSurface',
			reference: surface,
			definition: { ...snapshot.definition, source }
		});

	await tab('media-manager');
	await page.getByRole('button', { name: 'Threshold source', exact: true }).click();
	await tab('media-preview');
	const panel = page.locator('section[data-panel-id="media-preview"]');
	const transparency = panel.getByRole('button', { name: 'Show transparency' });
	await transparency.click();
	const view = panel.locator(
		'.native-preview[data-preview-state="available"][data-preview-installed="true"]'
	);
	await view.waitFor({ timeout: 60000 }).catch((error) => {
		throw new Error(native.log(), { cause: error });
	});
	const hwnd = Number(ownedWindowHandle(native.app.pid));

	const observations = [];
	async function expectPixels(phase, accepts) {
		const deadline = Date.now() + 15000;
		let colors;
		while (Date.now() < deadline) {
			const box = await view.boundingBox();
			assert(box && box.width > 100 && box.height > 100);
			const viewport = await page.evaluate(() => ({
				width: innerWidth,
				height: innerHeight,
				dpr: devicePixelRatio
			}));
			const { dpr } = viewport;
			const width = 96;
			const height = 4;
			const left = Math.round((box.x + box.width * 0.4) * dpr);
			const top = Math.round((box.y + box.height * 0.51) * dpr);
			const source = windowCaptureSource({ hwnd, left, top, width, height, viewport, dpr });
			const { stdout } = await run(
				'ffmpeg',
				[
					'-hide_banner',
					'-v',
					'error',
					'-init_hw_device',
					'd3d11va=owned:0',
					'-filter_hw_device',
					'owned',
					'-filter_complex',
					source + ',hwdownload,format=bgra',
					'-frames:v',
					'1',
					'-f',
					'rawvideo',
					'pipe:1'
				],
				{ windowsHide: true, timeout: 8000, encoding: 'buffer' }
			).catch((error) => {
				// Windows FFmpeg can fail while tearing down gfxcapture after writing the frame.
				if (error.code === 0xc0000005 && error.stdout?.length === width * height * 4) {
					return { stdout: error.stdout };
				}
				throw new Error(phase + ': ' + error.message, { cause: error });
			});
			assert.equal(stdout.length, width * height * 4);
			colors = Array.from({ length: width }, (_, index) => {
				const offset = (width + index) * 4;
				return [stdout[offset + 2], stdout[offset + 1], stdout[offset]];
			});
			if (accepts(colors)) {
				observations.push(phase);
				return;
			}
			await delay(60);
		}
		assert.fail(phase + ': ' + JSON.stringify(colors) + '\n' + native.log());
	}

	let nodes = await graph();
	const media = nodes.find((node) => node.uuid === reference.media);
	const fx = child(nodes, media, 'fx').node_id;
	const shader = (await addEffect(fx, 'shader')).created_node;
	nodes = await graph();
	const shaderMedia = nodes.find((node) => node.uuid === shader.uuid);
	const channelId = child(nodes, shaderMedia, 'channels').children[0];
	const channel = nodes.find((node) => node.node_id === channelId);
	await edit('media', {
		kind: 'ConfigureChannel',
		reference: { media: shader.uuid, channel: channel.uuid },
		source: {
			kind: 'Shader',
			format: 'ISF',
			textures: [null, null, null, null],
			input: {
				kind: 'Embedded',
				// Replace the moving particles with deterministic translucent color for pixel checks.
				code:
					'/*{"INPUTS":[{"NAME":"inputImage","TYPE":"image"}]}*/\n' +
					'void main() { gl_FragColor = vec4(1.0, 0.0, 0.0, 0.5); }'
			}
		}
	});
	await addEffect(fx, 'chromatic');
	const red = (colors) => colors.every(([r, g, b]) => r > 165 && g < 65 && b < 65);
	const whiteOverChecker = (colors) =>
		colors.every((rgb) => gray(rgb) && rgb[0] > 170 && rgb[0] < 215) &&
		new Set(colors.map(([r]) => r)).size > 1;
	const darkOverChecker = (colors) =>
		colors.every((rgb) => gray(rgb) && rgb[0] > 15 && rgb[0] < 70) &&
		new Set(colors.map(([r]) => r)).size > 1;
	await expectPixels('Shader and Chromatic Aberration render before surface assignment', red);

	const { created_node } = await addEffect(fx, 'threshold');
	nodes = await graph();
	const threshold = nodes.find((node) => node.uuid === created_node.uuid);
	const cutoff = child(nodes, threshold, 'cutoff');
	await set(child(nodes, threshold, 'softness'), { Float: 0.318 });
	await set(cutoff, { Float: 0.878 });
	await expectPixels('Threshold suppresses red in unassigned Final preview', darkOverChecker);
	await set(cutoff, { Float: 0.02 });
	await expectPixels('Live Threshold edits show white over the checkerboard', whiteOverChecker);
	await assign(reference);
	await set(cutoff, { Float: 0.878 });
	await expectPixels('Final preview still responds to Threshold after assignment', darkOverChecker);
	await assign(null);
	await set(cutoff, { Float: 0.02 });
	await expectPixels('Threshold still updates after the surface is disconnected', whiteOverChecker);
	await intent({ kind: 'patchMeta', node: threshold.node_id, patch: { enabled: false } });
	await expectPixels('Bypassing Threshold restores upstream color', red);

	const scene = child(nodes, media, 'particle_scene');
	const particles = child(nodes, scene, 'particles');
	// Five pools leave room for Optical Flow in the old budget only when the custom shader
	// or the Particle Editor view is absent.
	const capacity = particleChild(nodes, particles, 'capacity');
	await set(capacity, { Int: 1_100_000 });
	const { created_node: flowNode } = await addEffect(fx, 'optical_flow');
	nodes = await graph();
	const flow = nodes.find((node) => node.uuid === flowNode.uuid);
	// An enabled Motion Map with zero force is black, even though its upstream shader is red.
	await set(child(nodes, flow, 'strength'), { Float: 0 });
	await assign(reference);
	await transparency.click();
	await (await contentLock(panel)).click();
	// Give Media Preview its own dock so it stays visible under both main editor tabs.
	const inspectorGroup = dockTab('inspector').locator(
		'xpath=ancestor::*[contains(@class,"dv-groupview")][1]'
	);
	const bounds = await inspectorGroup.boundingBox();
	assert(bounds);
	await dockTab('media-preview').dragTo(inspectorGroup, {
		targetPosition: { x: bounds.width / 2, y: bounds.height * 0.9 }
	});
	const black = (colors) => colors.every((rgb) => Math.max(...rgb) <= 8);
	await tab('screen-warp');
	await page
		.locator('[data-panel-id="screen-warp"] .native-preview[data-preview-installed="true"]')
		.waitFor();
	await expectPixels('Optical Flow reaches Final with Screen Warping open', black);
	await tab('media-manager');
	await page.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	await page
		.locator('[data-panel-id="particle-editor"] .native-preview[data-preview-installed="true"]')
		.waitFor();
	await expectPixels('Optical Flow reaches Final with the Particle Editor open', black);
	await set(capacity, { Int: 2_000_000 });
	await intent({ kind: 'patchMeta', node: flow.node_id, patch: { enabled: false } });
	await expectPixels('The Custom Shader stays enabled in the Particle Editor', red);
	await intent({ kind: 'patchMeta', node: flow.node_id, patch: { enabled: true } });
	await expectPixels('Optical Flow runs alongside all eight particle pools', black);
	await tab('screen-warp');
	await expectPixels('Returning to Screen Warping preserves the Motion Map', black);

	console.log(JSON.stringify({ result: 'pass', observations }));
} finally {
	await native.close();
}
