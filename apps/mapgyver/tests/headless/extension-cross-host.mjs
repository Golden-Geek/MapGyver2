import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const [mapgyver, fixture, bundle, output] = process.argv.slice(2).map((arg) => path.resolve(arg));
assert(mapgyver && fixture && bundle && output, 'Pass the MapGyver build, Level fixture, portable author tool, and fresh evidence directory');
await mkdir(output);
const node = path.join(bundle, 'bin', process.platform === 'win32' ? 'node.exe' : 'node');
const cli = path.join(bundle, 'node_modules', '@golden', 'extension-tool', 'cli.mjs');
const authored = 'studio.cross-host';
const required = 'studio.required-media';
const mediaPoint = 'mapgyver.media.prepared-color';
const env = { ...process.env, PATH: process.platform === 'win32' ? path.join(process.env.SystemRoot, 'System32') : '/usr/bin:/bin' };
for (const name of ['NODE_OPTIONS', 'NODE_PATH', 'GOLDEN_EXTENSION_ARCHIVE', 'GOLDEN_EXTENSION_TEST', 'GOLDEN_EXTENSION_SDK_ARCHIVE']) {
	delete env[name];
}

function run(bin, args, expected = 0, overrides = {}) {
	const result = spawnSync(bin, args, { cwd: output, env: { ...env, ...overrides }, encoding: 'utf8', windowsHide: true, timeout: 30000 });
	assert.ifError(result.error);
	if (expected === null) assert(Number.isInteger(result.status) && result.status !== 0, result.stdout);
	else assert.equal(result.status, expected, result.stdout + result.stderr);
	return result;
}

const tool = (args) => JSON.parse(run(node, [cli, ...args, '--json']).stdout);
const sdk = path.join(output, 'sdk');
run(mapgyver, ['--export-extension-sdk', sdk]);
const host = path.join(sdk, 'sdk.json');

async function author(leaf, optionalMedia = false) {
	const project = path.join(output, leaf);
	tool(['create', project, '--id', authored, '--host', host]);
	const entry = path.join(project, 'extension.ts');
	const source = await readFile(entry, 'utf8');
	assert(source.includes('  contributes: [{'));
	let checked = source
		.replace('export default defineExtension({', `const greet = ({ name }: { name: string }) => ({ message: "Hello, " + name })

export default defineExtension({`)
		.replace('    ctx.features.bind("greet", ({ name }) => ({ message: "Hello, " + name }))', `    if (greet({ name: "Qualification" }).message !== "Hello, Qualification") throw new Error("Greeting differs on this host");
    ctx.features.bind("greet", greet)`);
	assert(checked.includes('Greeting differs on this host'));
	if (optionalMedia) {
		checked = checked.replace('version: "1.0.0"', 'version: "1.1.0"')
			.replace('  contributes: [{', `  optional: [{ id: "${mediaPoint}", major: 1, minMinor: 0 }],
  contributes: [
    { id: "invert", contract: "${mediaPoint}", major: 1, kind: "replace", handler: "invert",
      gatedBy: { id: "${mediaPoint}", major: 1 } }, {`)
			.replace('    ctx.features.bind("greet", greet)', `    ctx.features.bind("greet", greet)
    ctx.features.bind("invert", ([red, green, blue, alpha]) => [1 - red, 1 - green, 1 - blue, alpha])`);
	}
	await writeFile(entry, checked);
	const archive = project + '.golden-extension';
	const { inspection } = tool(['pack', project, '--host', host, '--out', archive]);
	const { authorTest } = tool(['test', project, '--host', host]);
	assert.deepEqual(authorTest.tests[0].actual, { message: 'Hello, reader' });
	return { archive, digest: inspection.digest };
}

const base = await author('independent-author');
const optional = await author('optional-media', true);
await mkdir(path.join(output, 'second-location'));
const repeat = await author('second-location/optional-media', true);
assert.equal(optional.digest, repeat.digest);
assert.deepEqual(await readFile(optional.archive), await readFile(repeat.archive));

const requiredProject = path.join(output, 'media-only');
await mkdir(requiredProject);
await writeFile(path.join(requiredProject, 'extension.ts'), `import { defineExtension } from '@golden/sdk'
export default defineExtension({
  id: '${required}', name: 'Required MapGyver media', version: '1.0.0',
  permissions: [], requires: [{ id: '${mediaPoint}', major: 1, minMinor: 0 }],
  contributes: [], activate() {}
})
`);
const requiredArchive = requiredProject + '.golden-extension';
const requiredDigest = tool(['pack', requiredProject, '--host', host, '--out', requiredArchive]).inspection.digest;
const fixtureSdk = path.join(output, 'fixture-sdk.json');
run(fixture, ['--export-extension-host', fixtureSdk]);
const { compatibility } = tool(['validate', optional.archive, '--host', fixtureSdk]);
assert.equal(compatibility.compatible, true);
assert.deepEqual(compatibility.missingOptionalFeatures, [`${mediaPoint}@1`]);
assert.deepEqual(compatibility.unavailableContributions, ['invert']);
await writeFile(path.join(output, 'optional-compatibility.json'), JSON.stringify(compatibility, null, 2));
const install = (plugin, { archive, digest }) => ['--install-extension', archive, '--enable-extension', plugin, digest];
const requiredLaunch = install(required, { archive: requiredArchive, digest: requiredDigest });

const fixtureRoot = path.join(output, 'fixture');
const fixtureEnvironment = {
	GOLDEN_EXTENSION_FIXTURE_GATE: fixtureRoot,
	GOLDEN_LEVEL_WORKBENCH_FIXTURE: '1'
};

async function exercise(executable, directory, environment, launchArgs, { digest, expectsOptional, acceptsMedia }) {
	await mkdir(directory, { recursive: true });
	const registryPath = path.join(directory, 'registry.json');
	const live = await openInitialScreenHeadless(directory, {
		executable, environment, launchArgs: [...launchArgs, '--export-extension-registry', registryPath]
	});
	let token;
	async function post(route, body) {
		const response = await fetch(`${live.base}/api/ui/${route}`, {
			method: 'POST', headers: { 'Content-Type': 'application/json', ...(token && { Authorization: `Bearer ${token}` }) },
			body: JSON.stringify(body), signal: AbortSignal.timeout(6000)
		});
		assert(response.ok, `${route} returned ${response.status}`);
		return response.json();
	}
	try {
		const registry = JSON.parse(await readFile(registryPath, 'utf8'));
		assert.equal(registry.status.active[authored].selection.digest, digest);
		assert.equal(Boolean(registry.status.active[required]), expectsOptional && acceptsMedia);
		const contributions = registry.plan.contributions
			.filter(({ package: selection }) => selection.package === authored)
			.map(({ key }) => key.implementation).sort();
		assert.deepEqual(contributions, expectsOptional && acceptsMedia ? [`${authored}:greet`, `${authored}:invert`] : [`${authored}:greet`]);
		const mediaBinding = registry.plan.active[authored].bindings.find(({ requirement }) => JSON.stringify(requirement).includes(mediaPoint));
		if (expectsOptional) {
			assert(mediaBinding);
			assert.equal(mediaBinding.required, false);
			assert.equal(mediaBinding.target?.kind ?? null, acceptsMedia ? 'host' : null);
		} else {
			assert.equal(mediaBinding, undefined);
		}
		({ token } = await post('session', {}));
		const snapshot = await post('snapshot', { scope: 'wholeGraph' });
		assert.equal(snapshot.history.undo_len, 0);
		const descriptor = registry.plan.features.find(({ descriptor }) => descriptor.key === `${authored}.greet@1`)?.descriptor;
		assert.equal(descriptor.defaultImplementation, `${authored}:greet`);
		return { descriptor, activation: 'guest greeting check passed' };
	} finally {
		await live.close();
		await writeFile(path.join(directory, 'host.log'), live.log());
	}
}

const mapEnvironment = { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' };
const baseFixture = path.join(output, 'fixture-base');
const baseMap = await exercise(mapgyver, path.join(output, 'mapgyver-base'), mapEnvironment, install(authored, base),
	{ digest: base.digest, expectsOptional: false, acceptsMedia: true });
const basePlain = await exercise(fixture, baseFixture, { ...fixtureEnvironment, GOLDEN_EXTENSION_FIXTURE_GATE: baseFixture },
	install(authored, base), { digest: base.digest, expectsOptional: false, acceptsMedia: false });
assert.deepEqual(baseMap, basePlain);

const map = await exercise(mapgyver, path.join(output, 'mapgyver'), mapEnvironment,
	[...install(authored, optional), ...requiredLaunch], { digest: optional.digest, expectsOptional: true, acceptsMedia: true });
const plain = await exercise(fixture, fixtureRoot, fixtureEnvironment, install(authored, optional),
	{ digest: optional.digest, expectsOptional: true, acceptsMedia: false });
assert.deepEqual(map, baseMap);
assert.deepEqual(plain, basePlain);

const refusal = run(fixture, [
	'--headless', '--no-frontend', '--no-remote', '--automation-shutdown-file', path.join(fixtureRoot, 'rejected.stop'), ...requiredLaunch
], null, { ...fixtureEnvironment, APPDATA: path.join(fixtureRoot, 'data') });
assert.match(refusal.stderr + refusal.stdout, /mapgyver\.media\.prepared-color/);
await writeFile(path.join(fixtureRoot, 'rejected.log'), refusal.stdout + refusal.stderr);
// Reopen the same profile to check that the failed activation preserved the portable package.
await mkdir(path.join(fixtureRoot, 'reopened'));
const reopened = await exercise(fixture, path.join(fixtureRoot, 'reopened'), fixtureEnvironment, [],
	{ digest: optional.digest, expectsOptional: true, acceptsMedia: false });
assert.deepEqual(reopened, plain);

const report = {
	archive: base.digest, optionalArchive: optional.digest, requiredArchive: requiredDigest,
	traces: { baseMap, baseFixture: basePlain, mapgyver: map, fixture: plain, reopened }
};
await writeFile(path.join(output, 'cross-host.json'), JSON.stringify(report, null, 2));
console.log(JSON.stringify(report));
