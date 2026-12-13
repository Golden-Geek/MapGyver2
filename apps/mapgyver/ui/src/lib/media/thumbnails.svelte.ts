import { SvelteMap } from 'svelte/reactivity';
import type { WorkbenchSession } from 'golden_ui';
import { invokeMediaEdit } from './operations';

const CACHE_LIMIT = 128;
const REQUEST_SPACING = 360;
const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** Grid and hover share one bounded cache and one still request at a time. */
export class MediaThumbnails {
	readonly images = new SvelteMap<string, string | null>();
	private session: WorkbenchSession | null = null;
	private generation = 0;
	private history = 0;
	private wanted: readonly string[] = [];
	private request: { media: string; abort: AbortController } | null = null;
	private nextSourceAt = 0;

	update(session: WorkbenchSession | null, generation: number, history: number, media: string[]) {
		if (session !== this.session || generation !== this.generation || history !== this.history) {
			this.clear();
			this.session = session;
			this.generation = generation;
			this.history = history;
		}
		const wanted = [...new Set(media)].slice(0, CACHE_LIMIT);
		for (const id of this.wanted) {
			if (!wanted.includes(id) && this.images.get(id) === null) this.images.delete(id);
		}
		this.wanted = wanted;
		if (this.request && !this.wanted.includes(this.request.media)) this.request.abort.abort();
		this.startNext();
	}

	private startNext() {
		const session = this.session;
		const preview = session?.client.browserPreview;
		if (this.request || !session || !preview) return;
		const media = this.wanted.find((id) => !this.images.has(id));
		if (!media) return;
		const request = { media, abort: new AbortController() };
		this.request = request;
		const revision = `${this.generation}.${this.history}`;
		const signal = request.abort.signal;
		void this.load(session, media, revision, signal)
			.catch(() => null)
			.then((image) => {
				if (signal.aborted) return;
				if (this.images.size >= CACHE_LIMIT) {
					const evicted = [...this.images.keys()].find((id) => !this.wanted.includes(id));
					if (evicted) {
						const url = this.images.get(evicted);
						if (url) URL.revokeObjectURL(url);
						this.images.delete(evicted);
					}
				}
				this.images.set(media, image ? URL.createObjectURL(image) : null);
			})
			.finally(() => {
				this.request = null;
				this.startNext();
			});
	}

	private async load(
		session: WorkbenchSession,
		media: string,
		revision: string,
		signal: AbortSignal
	): Promise<Blob | null> {
		const info = await invokeMediaEdit(session, {
			kind: 'InspectMediaPreview',
			query: { selected: media, document: null, channel: null, start: 0, count: 1 }
		});
		if (signal.aborted || info.kind !== 'MediaPreview' || !info.page.selected) return null;
		const reference = info.page.selected.reference;
		const preview = session.client.browserPreview;
		if (!preview) return null;
		await wait(Math.max(0, this.nextSourceAt - performance.now()));
		if (signal.aborted) return null;
		// Browser preview leases linger briefly. Pace distinct sources to leave room for live views.
		this.nextSourceAt = performance.now() + REQUEST_SPACING;
		const source = `media-thumbnail:${revision}:${JSON.stringify({ kind: 'Channel', reference })}`;
		const timeout = AbortSignal.any([signal, AbortSignal.timeout(5500)]);
		while (!timeout.aborted) {
			try {
				const frame = await preview(
					{ source, quality: 'low', after: null, refresh: false },
					timeout
				);
				if (frame) return frame.image;
			} catch {
				// A full lease table can free a slot while this request is waiting.
			}
			if (!timeout.aborted) await wait(125);
		}
		return null;
	}

	private clear() {
		this.request?.abort.abort();
		for (const url of this.images.values()) if (url) URL.revokeObjectURL(url);
		this.images.clear();
	}

	destroy() {
		this.wanted = [];
		this.clear();
	}
}
