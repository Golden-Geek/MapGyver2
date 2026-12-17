import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { runColorHost } from './extension-color-host.mjs';

const [archive, output] = process.argv.slice(2);
assert(archive && output && process.env.MAPGYVER_TEST_BINARY,
	'Set MAPGYVER_TEST_BINARY and pass the extension archive and a new output directory');
const filename = path.resolve(archive);
const directory = path.resolve(output);
await mkdir(directory);
const project = path.join(directory, 'color.mapgyver');
const contract = 'mapgyver.media.prepared-color@1';
const packageId = 'studio.invert-color';
const provider = `${packageId}:invert`;
const digest = createHash('sha256').update(await readFile(filename)).digest('hex');
const enable = ['--install-extension', filename, '--enable-extension', packageId, digest];
const run = (name, args, check) => runColorHost(directory, name, args, check);

const red = [255, 0, 0];
const cyan = [0, 255, 255];
let reference;
await run('enabled', enable, async ({ report, post, intent, media, frame }) => {
	assert.equal(report.status.active[packageId].selection.digest, digest);
	const choice = report.projectChoices.find((entry) => entry.contract === contract);
	assert(choice?.editable && choice.candidates.includes(provider));
	({ reference } = await media({ kind: 'CreateMediaByType', media_type: 'mapgyver.media.solid_color' }));
	const setColor = (rgba) => media({ kind: 'ConfigureChannel', reference, source: { kind: 'SolidColor', rgba } });
	await setColor([1, 0, 0, 1]);
	await frame('identity', reference, red);
	await intent({
		kind: 'setExtensionProjectChoice', contract, expected: null, requested: provider,
		project_generation: report.projectGeneration, registry_epoch: report.status.epoch
	});
	await frame('selected', reference, cyan);
	await intent({ kind: 'undo' });
	await frame('undo', reference, red);
	await intent({ kind: 'redo' });
	await frame('redo', reference, cyan);
	await setColor([0, 1, 0, 1]);
	await frame('authored input changed', reference, [255, 0, 255]);
	await intent({ kind: 'undo' });
	await frame('authored input restored', reference, cyan);
	await post('project-save', { path: project });
});
await run('missing', [], async ({ post, frame }) => {
	await post('project-load', { path: project });
	await frame('reopened without provider', reference, red);
});
await run('restored', enable, async ({ post, frame }) => {
	await post('project-load', { path: project });
	await frame('restored provider after reopen', reference, cyan);
});
