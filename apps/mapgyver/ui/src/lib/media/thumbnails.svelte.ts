import { SvelteMap, SvelteSet } from 'svelte/reactivity';
import type { WorkbenchSession } from 'golden_ui';
import { invokeMediaEdit } from './operations';
import { readThumbnail, saveThumbnail, type CachedThumbnail } from './thumbnail-cache';

const REQUEST_SPACING = 360;
const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** Grid and hover share cached stills and one render request at a time. */
export class MediaThumbnails {
	readonly images = new SvelteMap<string, string | null>();
	readonly queued = new SvelteSet<string>();
	private session: WorkbenchSession | null = null;
	private generation: number | null = null;
	private project: string | null = null;
	private revisions = new Map<string, string>();
	private openedRevisions = new Map<string, string>();
	private wanted: readonly string[] = [];
	private records = new Map<string, CachedThumbnail | null>();
	private reading = new Set<string>();
	private failed = new Map<string, string>();
	private request: { media: string; abort: AbortController } | null = null;
	private ready = false;
	private automatic = true;
	private nextSourceAt = 0;
	private requestId = 0;
	private readonly sourceId = Math.random().toString(36).slice(2);

	update(
		session: WorkbenchSession | null,
		generation: number | null,
		project: string | null,
		revisions: Map<string, string>,
		wanted: string[],
		ready: boolean,
		automatic: boolean
	) {
		const replaced = session !== this.session || generation !== this.generation;
		if (replaced) {
			this.clear();
			this.openedRevisions = revisions;
		}
		if (replaced || project !== this.project) {
			this.reading = new Set();
			if (project) {
				for (const [media, record] of this.records) {
					if (record) void saveThumbnail(project, media, record);
					else this.records.delete(media);
				}
			}
		}
		const active = this.request;
		if (
			active &&
			(!ready ||
				revisions.get(active.media) !== this.revisions.get(active.media) ||
				(!automatic && !this.queued.has(active.media)))
		) {
			active.abort.abort();
		}
		this.session = session;
		this.generation = generation;
		this.project = project;
		this.revisions = revisions;
		const visible = new Set(wanted);
		for (const id of this.wanted) if (!visible.has(id)) this.failed.delete(id);
		this.wanted = [...visible];
		this.ready = ready;
		if (automatic && !this.automatic) this.failed.clear();
		this.automatic = automatic;
		for (const id of this.queued) if (!revisions.has(id)) this.queued.delete(id);
		this.hydrate();
		this.startNext();
	}

	refresh(media: Iterable<string>) {
		for (const id of media) {
			if (!this.revisions.has(id) || this.queued.has(id)) continue;
			if (this.request?.media === id) this.request.abort.abort();
			this.queued.add(id);
		}
		this.startNext();
	}

	private hydrate() {
		const project = this.project;
		if (!project) return;
		const reading = this.reading;
		for (const media of this.wanted) {
			if (!this.revisions.has(media) || this.records.has(media) || reading.has(media)) continue;
			reading.add(media);
			void readThumbnail(project, media).then((still) => {
				if (reading !== this.reading) return;
				reading.delete(media);
				if (!this.records.has(media)) {
					// Keep the saved still on open. An edit after opening can make it dirty
					// even when its card is first scrolled into view after the edit.
					const opened = this.openedRevisions.get(media);
					this.records.set(media, still && { ...still, revision: opened ?? still.revision });
					if (still) this.show(media, still.image);
				}
				this.startNext();
			});
		}
	}

	private startNext() {
		const session = this.session;
		if (this.request || !this.ready || !session) return;
		const media =
			this.queued.values().next().value ??
			(this.automatic
				? this.wanted.find((id) => {
						const revision = this.revisions.get(id);
						return (
							revision !== undefined &&
							!this.reading.has(id) &&
							this.records.get(id)?.revision !== revision &&
							this.failed.get(id) !== revision
						);
					})
				: undefined);
		if (!media) return;
		const revision = this.revisions.get(media)!;
		const request = { media, abort: new AbortController() };
		this.request = request;
		const signal = request.abort.signal;
		void this.load(session, media, signal)
			.catch(() => null)
			.then(async (image) => {
				if (signal.aborted) return;
				const project = this.project;
				const still = image ? { revision, image } : null;
				if (project && still) await saveThumbnail(project, media, still);
				if (signal.aborted) return;
				this.queued.delete(media);
				if (still) {
					this.failed.delete(media);
					this.records.set(media, still);
					this.show(media, still.image);
					if (this.project && this.project !== project)
						void saveThumbnail(this.project, media, still);
				} else {
					this.failed.set(media, revision);
					if (!this.images.has(media)) this.images.set(media, null);
				}
			})
			.finally(() => {
				this.request = null;
				this.startNext();
			});
	}

	private show(media: string, image: Blob) {
		const previous = this.images.get(media);
		this.images.set(media, URL.createObjectURL(image));
		if (previous) URL.revokeObjectURL(previous);
	}

	private async load(
		session: WorkbenchSession,
		media: string,
		signal: AbortSignal
	): Promise<Blob | null> {
		await wait(Math.max(0, this.nextSourceAt - performance.now()));
		if (signal.aborted) return null;
		const info = await invokeMediaEdit(session, {
			kind: 'InspectMediaPreview',
			query: { selected: media, document: null, channel: null, start: 0, count: 1 }
		});
		if (signal.aborted || info.kind !== 'MediaPreview' || !info.page.selected) return null;
		const reference = info.page.selected.reference;
		const preview = session.client.browserPreview;
		if (!preview) return null;
		// The renderer retires failed still sources. Give a transient failure one fresh lease.
		for (let attempt = 0; attempt < 2 && !signal.aborted; attempt++) {
			// Leases linger briefly. Pace distinct sources to leave room for live views.
			this.nextSourceAt = performance.now() + REQUEST_SPACING;
			const revision = `${this.sourceId}.${++this.requestId}`;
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
		}
		return null;
	}

	private clear() {
		this.request?.abort.abort();
		for (const url of this.images.values()) if (url) URL.revokeObjectURL(url);
		this.images.clear();
		this.queued.clear();
		this.records.clear();
		this.failed.clear();
		this.reading = new Set();
	}

	destroy() {
		this.ready = false;
		this.clear();
	}
}
