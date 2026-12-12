import { buildPackage } from '../build-package.mjs';

await buildPackage(import.meta.url, ['slime.wgsl']);
