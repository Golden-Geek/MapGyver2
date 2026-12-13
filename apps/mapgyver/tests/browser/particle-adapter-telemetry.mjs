import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { open } from 'node:fs/promises';
import path from 'node:path';

const fields = [
	'timestamp',
	'index',
	'pci.bus_id',
	'pstate',
	'temperature.gpu',
	'clocks.current.graphics',
	'clocks.current.memory',
	'utilization.gpu',
	'utilization.memory',
	'power.draw',
	'clocks_event_reasons.active',
	'clocks_event_reasons.hw_slowdown',
	'clocks_event_reasons.hw_thermal_slowdown',
	'clocks_event_reasons.sw_thermal_slowdown',
	'clocks_event_reasons.sw_power_cap',
	'clocks_event_reasons.hw_power_brake_slowdown',
	'memory.used',
	'pcie.link.gen.current'
];

async function sample(command, args, output) {
	const stdout = await open(output, 'wx');
	let stderr;
	try {
		stderr = await open(output + '.stderr.log', 'wx');
		const child = spawn(command, args, {
			windowsHide: true,
			stdio: ['ignore', stdout.fd, stderr.fd]
		});
		const closed = once(child, 'close');
		closed.catch(() => {});
		await once(child, 'spawn');
		return async () => {
			if (child.exitCode === null && child.signalCode === null) child.kill();
			await closed;
		};
	} finally {
		await Promise.all([stdout.close(), stderr?.close()]);
	}
}

// Start after the authored views and Recorder have submitted work. WDDM's
// wildcard query must see the renderer's GPU engine instances at startup.
export async function beginAdapterTelemetry(directory, adapter) {
	const samplers = [];
	const finish = () => Promise.all(samplers.map((stop) => stop()));
	try {
		if (adapter.description.startsWith('NVIDIA ')) {
			const adapters = execFileSync(
				'nvidia-smi',
				['--query-gpu=index,name', '--format=csv,noheader,nounits'],
				{ windowsHide: true, encoding: 'utf8', timeout: 5000 }
			);
			const matches = adapters.split('\n').flatMap((line) => {
				const comma = line.indexOf(',');
				if (comma === -1 || line.slice(comma + 1).trim() !== adapter.description) return [];
				return [line.slice(0, comma).trim()];
			});
			assert.equal(matches.length, 1, 'Expected one NVIDIA adapter with the active DXGI device name');
			samplers.push(await sample(
				'nvidia-smi',
				['-i', matches[0], '--query-gpu=' + fields.join(','), '--format=csv,nounits', '-lms', '1000'],
				path.join(directory, 'adapter-nvidia.csv')
			));
		}
		samplers.push(await sample(
			'powershell',
			['-NoProfile', '-NonInteractive', '-File', 'apps/mapgyver/tests/native/gpu-engine-samples.ps1',
				'-AdapterKey', adapter.key],
			path.join(directory, 'adapter-engines.jsonl')
		));
	} catch (error) {
		await finish();
		throw error;
	}
	return finish;
}
