import assert from 'node:assert/strict';
import { on, once } from 'node:events';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const intent = {
	kind: 'invokeAppOperation',
	namespace: 'mapgyver.media',
	operation: 'edit',
	payload: { kind: 'InspectManager' }
};

async function checkIntentLogging(trace) {
	const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-intent-logging-'));
	let host, socket, token;

	async function post(route, body) {
		const response = await fetch(host.base + '/api/ui/' + route, {
			method: 'POST',
			headers: {
				'Content-Type': 'application/json',
				...(token && { Authorization: `Bearer ${token}` })
			},
			body: JSON.stringify(body),
			signal: AbortSignal.timeout(5000)
		});
		const result = await response.json();
		assert(response.ok, JSON.stringify(result));
		return result;
	}

	async function send(message) {
		const frames = on(socket, 'message', { signal: AbortSignal.timeout(5000) });
		socket.send(JSON.stringify(message));
		for await (const [event] of frames) {
			const { kind, update, request_id } = JSON.parse(event.data);
			if (kind === 'error' && request_id === message.request_id) assert.fail(event.data);
			if (
				kind === 'control' &&
				update.request_id === message.request_id &&
				(update.phase === 'applied' || update.phase === 'rejected')
			) {
				assert.equal(update.phase, 'applied', JSON.stringify(update));
				return update;
			}
		}
	}

	try {
		host = await openInitialScreenHeadless(directory, {
			environment: { GOLDEN_PERF_TRACE: trace }
		});
		token = (await post('session', {})).token;
		assert(token);
		assert((await post('intent', intent)).success);
		assert.deepEqual(
			(await post('intent/batch', [intent, intent])).map((ack) => ack.success),
			[true, true]
		);

		socket = new WebSocket(host.base.replace('http:', 'ws:') + '/api/ui/ws', [
			'golden-ui',
			`gc-session.${token}`
		]);
		await once(socket, 'open', { signal: AbortSignal.timeout(5000) });
		const single = await send({ kind: 'intent', request_id: 'single', intent });
		assert(single.acknowledgement.success);
		const batch = await send({
			kind: 'intentBatch',
			request_id: 'batch',
			intents: [intent, intent]
		});
		assert.deepEqual(
			batch.acknowledgements.map((ack) => ack.success),
			[true, true]
		);
	} finally {
		socket?.close();
		try {
			await host?.close();
		} finally {
			await rm(directory, { recursive: true, force: true });
		}
	}

	const log = host.log();
	for (const transport of ['ws', 'http']) {
		for (const entry of [
			'intent kind=invoke_app_operation',
			'intent kind=batch',
			'intent_batch count=2'
		]) {
			assert.equal(log.includes(`[ui-${transport}] ${entry}`), Boolean(trace), log);
		}
	}
}

await checkIntentLogging(undefined);
await checkIntentLogging('1');
console.log('HTTP and WebSocket intent timing are silent by default and available on demand.');
