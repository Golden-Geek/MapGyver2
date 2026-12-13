import { buildPackage } from '../build-package.mjs';

await buildPackage(import.meta.url, ['icon.svg', 'slime.wgsl']);
