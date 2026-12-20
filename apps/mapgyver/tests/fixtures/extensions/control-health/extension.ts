import { defineExtension, schema } from '@golden/sdk';

const id = 'studio.control-health';
const flags = schema.document(schema.boolean());

export default defineExtension({
	id,
	name: 'Control Health Probe',
	version: '1.0.0',
	dependencies: [{ id: 'studio.payload-audit', range: '^1' }],
	permissions: [
		{ kind: 'service', scope: 'inspect-payload', required: true },
		{ kind: 'service', scope: 'probe', required: true }
	],
	usesServices: [
		{ owner: 'studio.payload-audit', key: 'studio.payload-audit.checksum@1', methods: ['wait'] },
		{ owner: id, key: 'studio.control-health.probe@1', methods: ['never', 'park'] }
	],
	publishesServices: [{
		owner: id,
		key: 'studio.control-health.probe@1',
		minor: 0,
		effect: 'readOnly',
		cancellation: 'cancel',
		methods: [{
			id: 'never', handler: 'never', scope: 'probe', input: flags, output: flags,
			budget: { maxInputBytes: 16, maxOutputBytes: 16, timeoutMs: 2000 }
		}, {
			id: 'park', handler: 'park', scope: 'probe', input: flags, output: flags,
			budget: { maxInputBytes: 16, maxOutputBytes: 16, timeoutMs: 2000 }
		}]
	}],
	activate(ctx) {
		ctx.services.bind('never', () => new Promise<boolean>(() => {}));
		ctx.services.bind('park', (_, { services }) => {
			const wait = services.resolve('studio.payload-audit.checksum@1', 'wait');
			if (wait === null) throw new Error('Payload Audit wait is unavailable');
			// Keep the handler's promise pending while the native request is held.
			return new Promise<boolean>(() => { void wait(true).catch(() => {}); });
		});
	}
});
