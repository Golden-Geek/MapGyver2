import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { open, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const executable = path.resolve(
	process.env.MAPGYVER_PRESENTMON_BINARY ??
		'target/qualification-tools/presentmon-2.6.0/PresentMon-2.6.0-x64.exe'
);
const digest = 'b2a706bc6ad475749e3b7e3409263aa1e6906d45bdcf993f6dbc0f660188f1af';
const observer = 'apps/mapgyver/tests/native/particle_physical_screen.py';
const commandOptions = { windowsHide: true, encoding: 'utf8' };

export function selectPhysicalScreen(hardware, extent) {
	const eligible = hardware.displays.filter((display) => {
		const { primary, internal, bounds, refresh_rate: rate } = display;
		return !primary && internal === false &&
			bounds.extent.width === extent.width && bounds.extent.height === extent.height &&
			rate && rate.numerator === 60 * rate.denominator;
	});
	assert.equal(eligible.length, 1, 'Expected one external non-primary Screen at 1920×1080 and 60 Hz');
	return eligible[0];
}

export function physicalScreenPixels(target, pid, display, window) {
	const observation = JSON.parse(execFileSync(
		'python', ['-B', observer, 'pixels', target, String(pid), JSON.stringify(display.bounds)],
		{ ...commandOptions, timeout: 10000 }
	));
	if (window) assert.deepEqual(observation, window, 'Screen changed HWND or output identity');
	return observation;
}

export async function beginPhysicalScreenTrace(directory, pid, maximumSeconds) {
	const checksum = createHash('sha256').update(await readFile(executable)).digest('hex');
	assert.equal(checksum, digest, 'Pinned PresentMon executable checksum');
	const session = 'MapGyver-Screen-' + randomUUID();
	const csv = await open(path.join(directory, 'screen-present.csv'), 'wx');
	let stderr;
	let child;
	let closed;
	const deadline = performance.now() + maximumSeconds * 1000;
	try {
		stderr = await open(path.join(directory, 'screen-present.stderr.log'), 'wx');
		child = spawn(
			executable,
			[
				'--process_id', String(pid), '--session_name', session, '--output_stdout',
				'--v1_metrics', '--qpc_time', '--no_console_stats', '--no_track_input', '--no_track_gpu',
				'--timed', String(maximumSeconds), '--terminate_after_timed'
			],
			{ windowsHide: true, stdio: ['ignore', csv.fd, stderr.fd] }
		);
		closed = once(child, 'close');
		closed.catch(() => {});
		await once(child, 'spawn');
	} finally {
		await Promise.all([csv.close(), stderr?.close()]);
	}

	return async (measured) => {
		let forcedCleanup = false;
		try {
			const wait = measured ? Math.max(0, deadline - performance.now()) + 7000 : 2000;
			const naturalExit = await Promise.race([closed, delay(wait, null, { ref: false })]);
			if (naturalExit === null) {
				forcedCleanup = true;
				try {
					execFileSync(executable, ['--session_name', session, '--terminate_existing_session'],
						{ ...commandOptions, timeout: 5000 });
				} finally {
					if (child.exitCode === null && child.signalCode === null) child.kill();
				}
			}
		} finally {
			const [exitCode, signal] = await closed;
			await writeFile(path.join(directory, 'screen-present-collector.json'), JSON.stringify({
				pid, session, checksum, exitCode, signal, forcedCleanup
			}, null, 2));
		}
	};
}

export function analyzePhysicalScreen(directory, traces, source = 'particle') {
	return JSON.parse(execFileSync(
		'python', ['-B', observer, source === 'extension' ? 'extension-timing' : 'timing', directory, traces],
		{ ...commandOptions, timeout: 90000 }
	));
}
