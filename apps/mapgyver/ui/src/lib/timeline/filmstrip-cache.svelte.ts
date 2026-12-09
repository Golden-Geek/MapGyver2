import { SvelteMap } from 'svelte/reactivity';
import type { WorkbenchSession } from 'golden_ui';
import type { FilmFrame } from './filmstrip-grid';

const noFrames: readonly FilmFrame[] = [];
const byteLimit = 12 * 1024 * 1024;
const frameLimit = 240;
const sourceLimit = 64;

/** One low-quality seek at a time for the editor. Each clip queues only its next
 * missing frame so a long strip doesn't monopolize the still decoder. */
export class FilmstripCache {
	private sets = new SvelteMap<string, readonly FilmFrame[]>();
	private lru = new Map<string, { source: string; frame: FilmFrame; bytes: number }>();
	private queue = Promise.resolve();
	private bytes = 0;
	private closed = false;

	frames(source: string) {
		return this.sets.get(source) ?? noFrames;
	}

	load(
		source: string,
		time: number,
		to: number,
		key: string,
		request: NonNullable<WorkbenchSession['client']['browserPreview']>,
		signal: AbortSignal
	) {
		const job = async () => {
			if (this.closed || signal.aborted) return;
			const cached = this.lru.get(key);
			if (cached) {
				this.lru.delete(key);
				this.lru.set(key, cached);
				return;
			}
			const deadline = performance.now() + 3500;
			const requestSignal = AbortSignal.any([signal, AbortSignal.timeout(3500)]);
			while (!requestSignal.aborted && performance.now() < deadline) {
				try {
					const result = await request(
						{ source: key, quality: 'low', after: null, refresh: false },
						requestSignal
					);
					if (result && !requestSignal.aborted && !this.closed) {
						if (result.image.size <= byteLimit) this.insert(source, time, to, key, result.image);
						return;
					}
				} catch {
					// A source that isn't ready must not block other strips indefinitely.
				}
				if (!requestSignal.aborted) await new Promise((resolve) => setTimeout(resolve, 125));
			}
		};
		this.queue = this.queue.then(job, job);
		return this.queue;
	}

	private insert(source: string, time: number, to: number, key: string, image: Blob) {
		if (this.frames(source).length >= sourceLimit) {
			for (const [old, entry] of this.lru) {
				if (entry.source === source) {
					this.remove(old);
					break;
				}
			}
		}
		while (this.lru.size >= frameLimit || this.bytes + image.size > byteLimit)
			this.remove(this.lru.keys().next().value!);
		const frame = { time, to, url: URL.createObjectURL(image) };
		this.lru.set(key, { source, frame, bytes: image.size });
		this.bytes += image.size;
		this.sets.set(source, [...this.frames(source), frame]);
	}

	private remove(key: string) {
		const entry = this.lru.get(key);
		if (!entry) return;
		const { source, frame, bytes } = entry;
		this.lru.delete(key);
		this.bytes -= bytes;
		URL.revokeObjectURL(frame.url);
		const frames = this.frames(source).filter((candidate) => candidate !== frame);
		if (frames.length) this.sets.set(source, frames);
		else this.sets.delete(source);
	}

	destroy() {
		this.closed = true;
		for (const entry of this.lru.values()) URL.revokeObjectURL(entry.frame.url);
		this.lru.clear();
		this.sets.clear();
	}
}
