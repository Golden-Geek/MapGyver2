import { defineExtension } from '@golden/sdk';

export default defineExtension({
	id: 'lab.motion-kit',
	name: 'Inspection Motion Kit',
	version: '1.0.0',
	dependencies: [{ id: 'lab.rig', range: '^1' }],
	requires: [{ id: 'lab.rig.motion', owner: 'lab.rig', major: 1 }],
	permissions: [],
	contributes: [
		{
			id: 'calibrated',
			contract: 'lab.rig.motion',
			major: 1,
			kind: 'provide',
			handler: 'calibrated',
			data: { summary: 'Calibrate the inspection hinge.' }
		}
	],
	activate(context) {
		context.features.bind('calibrated', (degrees) => Math.min(180, Number(degrees) + 5));
	}
});
