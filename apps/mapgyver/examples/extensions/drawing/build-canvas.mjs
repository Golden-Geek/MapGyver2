import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

export function buildCanvas(output) {
	execFileSync(
		'rustc',
		[
			'--edition=2024',
			'--target=wasm32-unknown-unknown',
			'--crate-type=cdylib',
			'-Copt-level=s',
			'-Cpanic=abort',
			'-Cstrip=debuginfo',
			fileURLToPath(new URL('./canvas.rs', import.meta.url)),
			'-o',
			output
		],
		{ stdio: 'inherit' }
	);
}
