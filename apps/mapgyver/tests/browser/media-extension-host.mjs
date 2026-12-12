import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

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

	return { authenticate, post, intent, edit, graph, wait, pixels };
}

export function child(nodes, parent, decl) {
	return nodes.find((node) => parent.children?.includes(node.node_id) && node.decl_id === decl);
}
