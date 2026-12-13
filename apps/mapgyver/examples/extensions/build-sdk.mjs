import { copyFile, mkdir, readFile, writeFile } from 'node:fs/promises';
import { stripTypeScriptTypes } from 'node:module';
import path from 'node:path';
import { buildCanvas } from './drawing/build-canvas.mjs';

const [destination, packer] = process.argv.slice(2);
if (!destination || !packer)
	throw new Error('Usage: node build-sdk.mjs <SDK directory> <built Golden packer>');
const out = path.resolve(destination);
const source = (relative) => new URL(relative, import.meta.url);
const golden = (relative) => source(`../../../../golden/packages/golden-ui/${relative}`);
await mkdir(path.join(out, 'bin'), { recursive: true });
await mkdir(path.join(out, 'docs'), { recursive: true });
await copyFile(packer, path.join(out, 'bin', path.basename(packer)));
const instructions = (await readFile(source('./README.md'), 'utf8'))
	.replace('(drawing/README.md)', '(docs/drawing.md)')
	.replace('(slime/README.md)', '(docs/slime.md)');
await writeFile(path.join(out, 'README.md'), instructions);

for (const name of ['drawing', 'slime']) {
	const root = path.join(out, 'examples', name);
	await mkdir(root, { recursive: true });
	for (const file of ['extension.json', 'icon.svg']) {
		await copyFile(source(`${name}/${file}`), path.join(root, file));
	}
	const guide = (await readFile(source(`${name}/README.md`), 'utf8'))
		.replace('(extension.json)', `(../examples/${name}/extension.json)`)
		.replace('(slime.wgsl)', '(../examples/slime/slime.wgsl)');
	await writeFile(path.join(out, 'docs', `${name}.md`), guide);
	const html = (await readFile(source(`${name}/index.html`), 'utf8'))
		.replace('../editor.css', './editor.css')
		.replace('./editor.ts', './editor.js');
	await writeFile(path.join(root, 'index.html'), html);
	const css = (await readFile(source('./editor.css'), 'utf8')).replace(
		'golden_ui/style/colors.css',
		'./colors.css'
	);
	await writeFile(path.join(root, 'editor.css'), css);
	await copyFile(golden('style/colors.css'), path.join(root, 'colors.css'));
	if (name === 'slime') {
		await copyFile(source('slime/slime.wgsl'), path.join(root, 'slime.wgsl'));
		await copyFile(source('slime/input.css'), path.join(root, 'input.css'));
	} else {
		buildCanvas(path.join(root, 'canvas.wasm'));
		await copyFile(source('drawing/canvas.rs'), path.join(out, 'docs', 'drawing-canvas.rs'));
	}
	for (const [file, input] of [
		['panel', golden('extensions/panel.ts')],
		['viewport', golden('extensions/viewport.ts')],
		['editor', source(`${name}/editor.ts`)]
	]) {
		const js = stripTypeScriptTypes(await readFile(input, 'utf8')).replace(
			/golden_ui\/extensions\/(panel|viewport)/g,
			'./$1.js'
		);
		await writeFile(path.join(root, `${file}.js`), js);
	}
}
