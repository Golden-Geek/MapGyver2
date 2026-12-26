import assert from 'node:assert/strict';
import { localGenerationModel } from './local-generation-model.mjs';

export async function rigModel() {
	const transport = await localGenerationModel('fixture/inspection', {
		fallback: { degrees: 45 },
		check(payload) {
			assert.equal(payload.messages[0].content, 'Return a hinge angle in degrees.');
			const content = payload.messages[1].content;
			const text = typeof content === 'string' ? content : content.at(-1).text;
			assert(
				text === 'Calibrate the inspection hinge.' ||
					JSON.parse(text).directions === 'Calibrate the inspection hinge.'
			);
			assert.deepEqual(payload.response_format.json_schema.schema.required, ['degrees']);
		}
	});
	const { replyWith } = transport;
	transport.replyWith = (...values) => {
		replyWith(...values.map((value) => (typeof value === 'string' ? value : { degrees: value })));
	};
	return transport;
}
