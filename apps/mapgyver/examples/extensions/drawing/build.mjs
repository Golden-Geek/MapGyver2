import { buildPackage } from '../build-package.mjs';
import { buildCanvas } from './build-canvas.mjs';
import path from 'node:path';

await buildPackage(import.meta.url, ['icon.svg']);
buildCanvas(path.resolve(process.argv[2], 'canvas.wasm'));
