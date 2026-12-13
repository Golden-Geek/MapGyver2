import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { videoFile } from './video-file-fixture.mjs';

const host = await openNativeEditor();
let token;
let testFailure;

async function post(route, payload) {
	const response = await fetch(host.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: 'Bearer ' + token })
		},
		body: JSON.stringify(payload),
		signal: AbortSignal.timeout(5000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function edit(namespace, payload) {
	const result = await post('intent', {
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.' + namespace,
		operation: 'edit',
		payload
	});
	assert(result.success, JSON.stringify(result));
	return result.result.value;
}

try {
	token = (await post('session', {})).token;
	const first = await videoFile(host.directory, 'first.mp4', 'red', 'green');
	const second = await videoFile(host.directory, 'second.mp4', 'blue', 'yellow');
	const { reference: particles } = await edit('media', {
		kind: 'CreateMedia',
		media_kind: 'ParticleSystem',
		label: 'Cold Start Particles'
	});
	const { reference: video } = await edit('media', {
		kind: 'CreateMedia',
		media_kind: 'Video',
		label: 'Cold Start Video'
	});
	const setFile = (file) => edit('media', { kind: 'ConfigureVideoFile', reference: video, file });
	await setFile(first);
	const { snapshot } = await edit('screens', { kind: 'InspectManager' });
	const [screen] = snapshot.screens;
	assert.deepEqual(screen.surfaces[0].definition.source, particles);
	await edit('screens', {
		kind: 'DropSource',
		screen: screen.id,
		surface: null,
		source: video.channel
	});
	const project = path.join(host.directory, 'cold-start.mapgyver');
	assert((await post('project-save', { path: project })).ok);
	assert.equal((await post('project-load', { path: project })).path, project);
	const reopened = await edit('screens', { kind: 'InspectManager' });
	assert.deepEqual(
		new Set(reopened.snapshot.screens[0].surfaces.map((surface) => surface.definition.source)),
		new Set([particles, video])
	);

	async function frameAfter(action, limit) {
		const start = performance.now();
		await action();
		const footer = host.page.getByLabel('Video runtime');
		do {
			const { frame } = await edit('media', { kind: 'InspectVideoFrame', reference: video });
			if (frame && (await footer.getAttribute('data-state')) === 'Running') {
				return Math.round(performance.now() - start);
			}
			await delay(80);
		} while (performance.now() - start < limit);
		assert.fail(`No native video frame within ${limit} ms\n${host.log()}`);
	}

	// A native Screen output demands both sources from one cold renderer.
	const firstFrameMs = await frameAfter(
		() =>
			edit('screens', {
				kind: 'ConfigureScreen',
				screen: screen.id,
				definition: {
					enabled: true,
					target: {
						kind: 'Spout',
						sender: 'MapGyver Video Startup ' + randomUUID(),
						extent: { width: 320, height: 240 }
					}
				}
			}),
		15_000
	);
	const replacementFrameMs = await frameAfter(() => setFile(second), 5000);
	console.log(JSON.stringify({ firstFrameMs, replacementFrameMs }));
} catch (error) {
	testFailure = error;
	throw error;
} finally {
	await host.close().catch((error) => {
		if (testFailure)
			throw new AggregateError([testFailure, error], 'Cold playback and shutdown failed');
		throw error;
	});
}
