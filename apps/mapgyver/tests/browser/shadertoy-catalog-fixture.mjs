// Owned loopback responses with the same index, source, and image shapes as the public origins.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';

export const SHADERTOY_FIXTURE = {
	query: 'Buffered green',
	title: 'Buffered green fixture',
	id: 'ST0001',
	revision: 'f6d538adf936215ccf2d11ba9b4a6c79ccb448c5'
};

const thumbnail = Buffer.from(
	'/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4nICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/2wBDAQkJCQwLDBgNDRgyIRwhMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjL/wAARCAAJABADASIAAhEBAxEB/8QAFQABAQAAAAAAAAAAAAAAAAAAAAX/xAAUEAEAAAAAAAAAAAAAAAAAAAAA/8QAFQEBAQAAAAAAAAAAAAAAAAAABQb/xAAUEQEAAAAAAAAAAAAAAAAAAAAA/9oADAMBAAIRAxEAPwCSADRL/9k=',
	'base64'
);

export async function startShaderToyFixture() {
	const requests = [];
	const ids = Array.from({ length: 33 }, (_, index) => `ST${String(index + 1).padStart(4, '0')}`);
	const label = (id) => (id === SHADERTOY_FIXTURE.id ? SHADERTOY_FIXTURE.title : `Shader ${id}`);
	const server = createServer((request, response) => {
		const url = new URL(request.url, 'http://127.0.0.1');
		const route = url.pathname;
		requests.push({ route, credentials: url.searchParams.has('key') });
		if (request.method !== 'GET') return response.writeHead(405).end();
		if (url.searchParams.has('key')) return response.writeHead(400).end();
		if (route === '/index.tsv') {
			return response
				.writeHead(200)
				.end(
					`# ${SHADERTOY_FIXTURE.revision}\n` +
						ids.map((id) => `${id}\t${Number(id === 'ST0002')}\t${label(id)}\n`).join('')
				);
		}
		if (route === `/media/shaders/${SHADERTOY_FIXTURE.id}.jpg`) {
			return response.writeHead(200, { 'Content-Type': 'image/jpeg' }).end(thumbnail);
		}
		const id = /^\/shaders\/([a-zA-Z0-9]{6})\.json$/.exec(route)?.[1];
		if (!ids.includes(id)) return response.writeHead(404).end();
		response.writeHead(200, { 'Content-Type': 'application/json' }).end(
			JSON.stringify({
				Shader: {
					info: { id, name: label(id), username: 'MapGyver Fixture', published: 3 },
					renderpass: [
						{
							name: 'Common',
							type: 'common',
							code: '// SPDX-License-Identifier: CC0-1.0\nvec4 green() { return vec4(0.0, 1.0, 0.0, 1.0); }'
						},
						{
							name: 'Feedback field',
							type: 'buffer',
							outputs: [{ id: 7, channel: 0 }],
							code: 'void mainImage(out vec4 c, in vec2 p) { c = green(); }'
						},
						{
							name: 'Image',
							type: 'image',
							inputs: [
								{ id: 7, channel: 0, ctype: 'buffer' },
								...(id === 'ST0002' ? [{ id: 8, channel: 1, ctype: 'texture' }] : [])
							],
							code: 'void mainImage(out vec4 c, in vec2 p) { c = textureLod(iChannel0, (p + iMouse.xy) / iResolution.xy, 0.0); }'
						}
					]
				}
			})
		);
	});
	server.listen(0, '127.0.0.1');
	await once(server, 'listening');
	const port = server.address().port;
	assert(port > 0);
	return { port, requests, close: () => new Promise((resolve) => server.close(resolve)) };
}
