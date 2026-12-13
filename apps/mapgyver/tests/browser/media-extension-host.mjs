import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

export async function installExtensionArchive(directory, archive) {
	const data = path.join(directory, 'data');
	await mkdir(data);
	const variable = process.platform === 'win32' ? 'APPDATA' : 'XDG_DATA_HOME';
	execFileSync(process.env.MAPGYVER_TEST_BINARY, ['--install-extension', path.resolve(archive)], {
		env: { ...process.env, [variable]: data },
		stdio: 'inherit',
		timeout: 10000
	});
}

export function mediaExtensionHost(host) {
	let token;

	async function request(route, payload) {
		const response = await fetch(host.base + '/api/ui/' + route, {
			method: 'POST',
			headers: {
				'content-type': 'application/json',
				...(token ? { authorization: 'Bearer ' + token } : {})
			},
			body: JSON.stringify(payload),
			signal: AbortSignal.timeout(8000)
		});
		assert(
			response.ok,
			route + ': ' + response.status + ' ' + (response.ok ? '' : await response.text())
		);
		return response;
	}
	const post = async (route, payload) => (await request(route, payload)).json();
	async function intent(value) {
		const ack = await post('intent', value);
		assert(ack.success, JSON.stringify(ack) + '\n' + host.log().slice(-3000));
		return ack.result?.value;
	}
	const edit = (payload, namespace = 'mapgyver.media') =>
		intent({ kind: 'invokeAppOperation', namespace, operation: 'edit', payload });
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	async function wait(read, accept, label) {
		const deadline = Date.now() + 12000;
		for (;;) {
			const value = await read();
			if (accept(value)) return value;
			assert(
				Date.now() < deadline,
				label + ': ' + JSON.stringify(value) + '\n' + host.log().slice(-3000)
			);
			await delay(40);
		}
	}

	async function authenticate() {
		token = (await post('session', {})).token;
	}

	async function pixels(page, source, positions) {
		const response = await request('browser-preview', {
			source: JSON.stringify(source),
			quality: 'high',
			refresh: true
		});
		if (response.status !== 200 || !response.headers.get('content-type')?.includes('image/'))
			return null;
		return page.evaluate(
			async ({ bytes, positions }) => {
				const bitmap = await createImageBitmap(new Blob([new Uint8Array(bytes)]));
				const ctx = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
				ctx.drawImage(bitmap, 0, 0);
				bitmap.close();
				return positions.map(([x, y]) =>
					[...ctx.getImageData(x * ctx.canvas.width, y * ctx.canvas.height, 1, 1).data].slice(0, 3)
				);
			},
			{ bytes: [...new Uint8Array(await response.arrayBuffer())], positions }
		);
	}

	async function createFromMenu(page, label, category) {
		const panel = page.locator('[data-panel-id="media-manager"]');
		await panel.getByTitle('Create media or folder').getByRole('button').click();
		const branch = page.getByRole('menuitem', { name: category, exact: true });
		await branch.locator('img.gc-context-item-icon').waitFor();
		await branch.click();
		if (category === 'Simulation')
			await page.getByRole('menuitem', { name: 'Particle System', exact: true }).waitFor();
		const choice = page.getByRole('menuitem', { name: label, exact: true });
		const icon = await choice.locator('img.gc-context-item-icon').getAttribute('src');
		assert.match(icon, /^data:image\/svg\+xml;base64,/);
		await choice.click();
		const row = panel.locator('.outliner-item-content').filter({
			has: page.getByRole('button', { name: label, exact: true })
		});
		assert.equal(await row.locator('img.outliner-item-icon').getAttribute('src'), icon);
		return wait(
			async () => {
				const nodes = await graph();
				const media = nodes.find(
					(node) => node.node_type === 'mapgyver.media' && node.meta.label === label
				);
				const channels = nodes.find(
					(node) =>
						media?.children.includes(node.node_id) && node.node_type === 'mapgyver.media.channels'
				);
				const channel = nodes.find(
					(node) =>
						channels?.children.includes(node.node_id) && node.node_type === 'mapgyver.media.channel'
				);
				return media && channel ? { media: media.uuid, channel: channel.uuid } : null;
			},
			(reference) => !!reference,
			label + ' created from Add Media'
		);
	}

	async function verifyInspectorParameter(page, media, label, folder, field, value) {
		const read = async () => {
			const nodes = await graph();
			const owner = nodes.find((node) => node.uuid === media);
			const settings = mediaExtensionSettings(nodes, owner);
			return child(nodes, child(nodes, settings, folder), `${folder}/${field}`);
		};
		const parameter = await read();
		assert.equal(parameter.data.kind, 'parameter');
		const initialValue = parameter.data.param.value.Float;
		assert(Number.isFinite(initialValue) && initialValue !== value);
		await page
			.locator('[data-panel-id="media-manager"]')
			.getByRole('button', { name: label, exact: true })
			.click();
		const input = page
			.locator(`[data-panel-id="inspector"][data-inspected-uuid="${media}"]`)
			.locator(`.parameter-inspector[data-node-id="${parameter.node_id}"] input.number-field`);
		for (const next of [value, initialValue]) {
			await input.fill(String(next));
			await input.press('Enter');
			await wait(
				async () => (await read()).data.param.value.Float,
				(actual) => actual === next,
				`${parameter.meta.label} edited in the Media Inspector`
			);
		}
	}

	async function duplicateMedia(uuid) {
		const before = await graph();
		const owner = before.find((node) => node.uuid === uuid);
		const parent = before.find((node) => node.children?.includes(owner.node_id));
		await intent({ kind: 'duplicateNode', source: owner.node_id, new_parent: parent.node_id });
		const existing = new Set(before.map((node) => node.uuid));
		const duplicate = (await graph()).find(
			(node) => node.node_type === 'mapgyver.media' && !existing.has(node.uuid)
		);
		assert(duplicate, 'Media can be duplicated');
		return duplicate.uuid;
	}

	return {
		authenticate,
		request,
		post,
		intent,
		edit,
		graph,
		wait,
		pixels,
		createFromMenu,
		verifyInspectorParameter,
		duplicateMedia
	};
}

export function child(nodes, parent, decl) {
	return nodes.find((node) => parent.children?.includes(node.node_id) && node.decl_id === decl);
}

export function mediaExtensionSettings(nodes, media) {
	return child(nodes, child(nodes, media, 'parameters'), 'parameters/extension_settings');
}

export function panelParameterControl(controls, label, selector) {
	return controls
		.locator('.parameter-inspector')
		.filter({ has: controls.page().getByText(label, { exact: true }) })
		.locator(selector);
}

export async function editorPixels(panel, positions) {
	return panel.locator('img').evaluate((image, positions) => {
		if (!image.complete || !image.naturalWidth) return null;
		const canvas = new OffscreenCanvas(image.naturalWidth, image.naturalHeight);
		const ctx = canvas.getContext('2d');
		ctx.drawImage(image, 0, 0);
		return positions.map(([x, y]) =>
			[...ctx.getImageData(x * canvas.width, y * canvas.height, 1, 1).data].slice(0, 3)
		);
	}, positions);
}
