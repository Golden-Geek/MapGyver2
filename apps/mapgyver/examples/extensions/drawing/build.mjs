import { copyFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';

const destination = process.argv[2];
if (!destination) throw new Error('Usage: node build.mjs <package-directory>');
const root = fileURLToPath(new URL('.', import.meta.url));
const outDir = resolve(destination);
if (outDir === resolve(root))
	throw new Error('Choose a build directory outside the package source');
await build({
	root,
	base: './',
	configFile: false,
	build: {
		outDir,
		emptyOutDir: false,
		rollupOptions: {
			output: { entryFileNames: 'assets/editor.js', assetFileNames: 'assets/[name][extname]' }
		}
	}
});
await copyFile(new URL('./extension.json', import.meta.url), resolve(outDir, 'extension.json'));
