import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';

export async function rigModel() {
	const model = 'fixture/inspection';
	const calls = [];
	let hold = false;
	let closed = 0;
	const server = createServer(async (request, response) => {
		try {
			response.setHeader('content-type', 'application/json');
			if (request.method === 'GET' && request.url === '/api/v1/models') {
				response.end(
					JSON.stringify({
						models: [{ type: 'llm', key: model, loaded_instances: [{ id: model }] }]
					})
				);
				return;
			}
			assert.equal(request.method, 'POST');
			assert.equal(request.url, '/v1/chat/completions');
			assert.equal(request.headers.authorization, undefined);
			let body = '';
			for await (const chunk of request) body += chunk;
			const payload = JSON.parse(body);
			assert.equal(payload.model, model);
			assert.deepEqual(
				payload.messages.map((message) => message.content),
				['Return a hinge angle in degrees.', 'Calibrate the inspection hinge.']
			);
			assert.deepEqual(payload.response_format.json_schema.schema.required, ['degrees']);
			calls.push(payload);
			if (hold) {
				response.once('close', () => closed++);
				return;
			}
			response.end(
				JSON.stringify({
					choices: [{ finish_reason: 'stop', message: { content: '{"degrees":45}' } }],
					usage: { prompt_tokens: 18, completion_tokens: 4 }
				})
			);
		} catch (error) {
			response.statusCode = 400;
			response.end(JSON.stringify({ error: String(error) }));
		}
	});
	server.listen(0, '127.0.0.1');
	await once(server, 'listening');
	return {
		model,
		port: server.address().port,
		calls,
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
