import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';

export async function localGenerationModel(model, { fallback, check }) {
	const calls = [];
	const results = [];
	let hold = false;
	let closed = 0;
	const server = createServer(async (request, response) => {
		const send = (payload) => response.end(JSON.stringify(payload));
		try {
			response.setHeader('content-type', 'application/json');
			if (request.method === 'GET' && request.url === '/api/v1/models') {
				send({
					models: [
						{
							type: 'llm',
							key: model,
							capabilities: { vision: true },
							loaded_instances: [{ id: model }]
						}
					]
				});
				return;
			}
			assert.equal(request.method, 'POST');
			assert.equal(request.url, '/v1/chat/completions');
			assert.equal(request.headers.authorization, undefined);
			let body = '';
			for await (const chunk of request) body += chunk;
			const payload = JSON.parse(body);
			assert.equal(payload.model, model);
			check(payload);
			calls.push(payload);
			if (hold) {
				response.once('close', () => closed++);
				return;
			}
			const queued = results.shift() ?? fallback;
			const result = typeof queued === 'function' ? queued(payload) : queued;
			if (typeof result === 'string') {
				response.statusCode = 400;
				send({ error: result });
				return;
			}
			assert(result, 'Supply a model response for this request');
			send({
				choices: [{ finish_reason: 'stop', message: { content: JSON.stringify(result) } }],
				usage: { prompt_tokens: 18, completion_tokens: 4 }
			});
		} catch (error) {
			response.statusCode = 400;
			send({ error: String(error) });
		}
	});
	server.listen(0, '127.0.0.1');
	await once(server, 'listening');
	return {
		model,
		port: server.address().port,
		calls,
		replyWith(...values) {
			results.push(...values);
		},
		holdNext() {
			hold = true;
		},
		release() {
			hold = false;
		},
		get closed() {
			return closed;
		},
		async close() {
			server.closeAllConnections();
			await new Promise((resolve) => server.close(resolve));
		}
	};
}
