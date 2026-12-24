import { defineExtension } from '@golden/sdk';

export default defineExtension({
	id: 'lab.sensor-clearance',
	name: 'Inspection Sensor Clearance',
	version: '1.0.0',
	dependencies: [{ id: 'lab.rig', range: '^1.1' }],
	requires: [{ id: 'lab.rig.sensor-clearance', owner: 'lab.rig', major: 1 }],
	contributes: [
		{
			id: 'measure-travel',
			contract: 'lab.rig.sensor-clearance',
			major: 1,
			kind: 'provide',
			handler: 'measure-travel',
			data: { summary: 'Measure the sensor travel against the rig clearance.' }
		}
	],
	activate(context) {
		context.features.bind('measure-travel', ({ angleDegrees, leverMetres, limitMetres }) => {
			// A sensor at this radius travels a chord between its original and final poses.
			const travelMetres = 2 * leverMetres * Math.sin((angleDegrees * Math.PI) / 360);
			return { travelMetres, withinLimit: travelMetres <= limitMetres };
		});
	}
});
