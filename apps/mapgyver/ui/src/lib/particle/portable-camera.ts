import { invokeDesktopCommand } from 'golden_ui/host/desktop';
import type { ChannelReference } from '../preview/generated/ChannelReference';
import type { PortableParticleRequest } from '../preview/generated/PortableParticleRequest';

type CameraRequest = Extract<PortableParticleRequest, { kind: 'mapgyverParticleCamera' }>;

export function viewIdentity(): string {
	const bytes = globalThis.crypto.getRandomValues(new Uint8Array(16));
	bytes[6] = (bytes[6] & 15) | 64;
	bytes[8] = (bytes[8] & 63) | 128;
	const hex = [...bytes].map((byte) => byte.toString(16).padStart(2, '0')).join('');
	return [
		hex.slice(0, 8),
		hex.slice(8, 12),
		hex.slice(12, 16),
		hex.slice(16, 20),
		hex.slice(20)
	].join('-');
}

function command(request: PortableParticleRequest) {
	return invokeDesktopCommand<string>(
		'native_presentation_control',
		{ request: JSON.stringify(request) },
		'particle-camera'
	);
}

/** One outstanding camera write and one coalesced next value while navigating. */
export function createParticleCamera(view: string) {
	let queued: CameraRequest | undefined;
	let pending = false;
	let frame = 0;
	let disposed = false;
	function schedule() {
		if (!disposed && !pending && !frame && queued) frame = requestAnimationFrame(send);
	}
	async function send() {
		frame = 0;
		const request = queued;
		queued = undefined;
		if (disposed || !request) return;
		pending = true;
		try {
			await command(request);
		} finally {
			pending = false;
			schedule();
		}
	}
	return {
		update(
			project_generation: number,
			reference: ChannelReference,
			parameters: CameraRequest['parameters']
		) {
			queued = { kind: 'mapgyverParticleCamera', project_generation, reference, view, parameters };
			schedule();
		},
		observe(
			project_generation: number,
			reference: ChannelReference,
			receive: (status: string | null) => void
		) {
			let closed = false;
			let timer: ReturnType<typeof setTimeout>;
			async function poll() {
				try {
					const json = await command({
						kind: 'mapgyverParticleStatus',
						project_generation,
						reference,
						view
					});
					if (!closed) receive(json ? (JSON.parse(json) as string | null) : null);
				} finally {
					if (!closed) timer = setTimeout(poll, 350);
				}
			}
			void poll();
			return () => {
				closed = true;
				clearTimeout(timer);
			};
		},
		dispose() {
			disposed = true;
			queued = undefined;
			if (frame) cancelAnimationFrame(frame);
		}
	};
}
