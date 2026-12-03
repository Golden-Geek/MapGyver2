import { createHash } from 'node:crypto';

// Minimal server-side fixture for the feedback frames emitted by a Unity-style OSCQuery peer.
export function attachOscQueryFeedback(server) {
	const commands = [];
	const clients = new Map();
	const magic = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';
	server.on('upgrade', (request, socket, head) => {
		const key = createHash('sha1')
			.update(request.headers['sec-websocket-key'] + magic)
			.digest('base64');
		socket.write(
			'HTTP/1.1 101 Switching Protocols\r\n' +
				'Upgrade: websocket\r\nConnection: Upgrade\r\n' +
				`Sec-WebSocket-Accept: ${key}\r\n\r\n`
		);
		const paths = new Set();
		clients.set(socket, paths);
		let buffered = Buffer.alloc(0);
		function read(chunk) {
			buffered = Buffer.concat([buffered, chunk]);
			while (buffered.length >= 2) {
				let length = buffered[1] & 127;
				let offset = 2;
				if (length === 126) {
					if (buffered.length < 4) return;
					length = buffered.readUInt16BE(2);
					offset = 4;
				}
				if ((buffered[1] & 128) === 0 || length === 127) return socket.destroy();
				if (buffered.length < offset + 4 + length) return;
				const opcode = buffered[0] & 15;
				const mask = buffered.subarray(offset, offset + 4);
				const text = buffered.subarray(offset + 4, offset + 4 + length);
				buffered = buffered.subarray(offset + 4 + length);
				if (opcode === 8) return socket.end();
				if (opcode !== 1) continue;
				for (let i = 0; i < text.length; i++) text[i] ^= mask[i % 4];
				const { COMMAND: command, DATA: path } = JSON.parse(text.toString());
				commands.push({ command, path });
				if (command === 'LISTEN') paths.add(path);
				if (command === 'IGNORE') paths.delete(path);
			}
		}
		socket.on('data', read);
		socket.on('error', () => socket.destroy());
		socket.on('close', () => clients.delete(socket));
		if (head.length) read(head);
	});

	const string = (value) => {
		const bytes = Buffer.from(value);
		const padded = Buffer.alloc((bytes.length + 4) & ~3);
		bytes.copy(padded);
		return padded;
	};
	return {
		commands,
		clientCount: () => clients.size,
		send(path, tags, args) {
			const body = Buffer.concat([
				string(path),
				string(',' + tags),
				...args.map((value, i) => {
					if (tags[i] === 's') return string(value);
					const data = Buffer.alloc(4);
					if (tags[i] === 'f') data.writeFloatBE(value);
					else data.writeInt32BE(value);
					return data;
				})
			]);
			const header =
				body.length < 126
					? Buffer.from([0x82, body.length])
					: Buffer.from([0x82, 126, body.length >> 8, body.length & 255]);
			for (const [socket, paths] of clients) {
				if (paths.has(path)) socket.write(Buffer.concat([header, body]));
			}
		},
		close() {
			for (const socket of clients.keys()) socket.destroy();
		}
	};
}
