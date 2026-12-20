import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const read = (name) => readFileSync(new URL('../' + name, import.meta.url), 'utf8');
const packageData = JSON.parse(read('extension.ts').split('defineExtension(')[1].split(');\n')[0]);
const scene = JSON.parse(read('scene.json'));
const fields = packageData.authoredTypes[0].fields;
const find = (path, items = fields) =>
	path.split('/').reduce(
		(n, k) => {
			const child = n.definition.fields.find((f) => f.id === k);
			assert(child, path);
			return child;
		},
		{ definition: { fields: items } }
	);
let count = 0;
function validate(items) {
	for (const f of items) {
		assert(f.help.trim(), f.id);
		if (f.definition.kind === 'curve') continue;
		if (f.definition.kind !== 'parameter') {
			validate(f.definition.fields);
			continue;
		}
		count++;
		if (
			f.label.includes('(m)') ||
			['speed', 'frequency', 'amount', 'stagger', 'fade_in'].includes(f.id)
		)
			assert.equal(f.definition.constraints.range?.max, undefined, f.id);
	}
}
validate(fields);
assert.deepEqual(scene.unitFactors, { m: 1, cm: 100, mm: 1000 });
for (const path of Object.values(scene.bindings))
	assert.equal(find(path).definition.kind, 'parameter');
for (const key of ['cloud/appearance/far', 'camera/focus'])
	assert(find(key).definition.canBeDisabled);
assert.deepEqual(
	scene.modifierTypes.map((m) => m.label),
	['Wave', 'Attraction', 'Vortex', 'Scatter', 'Noise', 'Custom']
);
for (const type of scene.modifierTypes) {
	const items = find(type.path).definition.fields;
	for (const path of Object.values(type.bindings))
		assert.equal(find(path, items).definition.kind, path === 'curve' ? 'curve' : 'parameter');
	assert.deepEqual(find(type.bindings.curve, items).definition, {
		kind: 'curve',
		canBeDisabled: true,
		enabled: false
	});
	assert(!items.some((f) => f.label === 'Behavior'));
	assert.equal(!!type.bindings.code, type.label === 'Custom');
}
assert(!fields.some((f) => f.id === 'behavior'));
console.log('Verified descriptions, ranges and paths for', count, 'parameter declarations');
