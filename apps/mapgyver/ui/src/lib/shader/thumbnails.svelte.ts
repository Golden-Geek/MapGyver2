import { SvelteMap } from 'svelte/reactivity';
import type { ShaderLibraryEntry } from '../media/generated/ShaderLibraryEntry';
import type { ShaderLibraryThumbnail } from '../media/generated/ShaderLibraryThumbnail';
import { loadLibraryThumbnail, type OnlineShaderSource } from './library';

const cacheLimit = 96;
const requestLimit = 4;

interface Target {
	element: HTMLElement;
	provider: OnlineShaderSource;
	id: string;
	thumbnail: string;
	key: string;
}

export const thumbnailKey = (provider: OnlineShaderSource, entry: ShaderLibraryEntry) =>
	`${provider}:${entry.id}:${entry.thumbnail}`;

export class CatalogThumbnails {
	readonly images = new SvelteMap<string, ShaderLibraryThumbnail | null>();
	private readonly cache = new Map<string, ShaderLibraryThumbnail | null>();
	private readonly targets = new Map<Element, Target>();
	private readonly nearby = new Set<Target>();
	private readonly pending = new Map<string, OnlineShaderSource>();
	private observer?: IntersectionObserver;
	private scrollArea?: Element;

	observe(element: HTMLElement, provider: OnlineShaderSource, entry: ShaderLibraryEntry) {
		if (!entry.thumbnail) return;
		const target = {
			element,
			provider,
			id: entry.id,
			thumbnail: entry.thumbnail,
			key: thumbnailKey(provider, entry)
		};
		this.targets.set(element, target);
		if (!this.observer) {
			this.scrollArea = element.closest('.entries') ?? undefined;
			this.observer = new IntersectionObserver(this.onIntersection, {
				root: this.scrollArea,
				rootMargin: '64px 0px'
			});
		}
		this.observer.observe(element);
		return {
			destroy: () => {
				this.observer?.unobserve(element);
				this.targets.delete(element);
				this.nearby.delete(target);
				this.images.delete(target.key);
				if (this.targets.size === 0) {
					this.observer?.disconnect();
					this.observer = undefined;
					this.scrollArea = undefined;
				}
			}
		};
	}

	retryMissing(provider: OnlineShaderSource) {
		for (const [key, preview] of this.cache) {
			if (key.startsWith(`${provider}:`) && !preview?.image) this.cache.delete(key);
		}
		for (const [key, preview] of this.images) {
			if (key.startsWith(`${provider}:`) && !preview?.image) this.images.delete(key);
		}
		this.pump();
	}

	private onIntersection = (entries: IntersectionObserverEntry[]) => {
		for (const entry of entries) {
			const target = this.targets.get(entry.target);
			if (!target) continue;
			if (!entry.isIntersecting) {
				this.nearby.delete(target);
				this.images.delete(target.key);
				continue;
			}
			this.nearby.add(target);
			if (this.cache.has(target.key)) {
				const preview = this.cache.get(target.key) ?? null;
				this.cache.delete(target.key);
				this.cache.set(target.key, preview);
				this.images.set(target.key, preview);
			}
		}
		this.pump();
	};

	private pump() {
		if (!this.scrollArea || this.pending.size >= requestLimit) return;
		const viewport = this.scrollArea.getBoundingClientRect();
		while (this.pending.size < requestLimit) {
			const isfBusy = [...this.pending.values()].includes('isf');
			const eligible = [...this.nearby].filter(
				(target) =>
					!this.cache.has(target.key) &&
					!this.images.has(target.key) &&
					!this.pending.has(target.key) &&
					(target.provider !== 'isf' || !isfBusy)
			);
			const target =
				eligible.find(({ element }) => {
					const box = element.getBoundingClientRect();
					return box.bottom > viewport.top && box.top < viewport.bottom;
				}) ?? eligible[0];
			if (!target) return;
			this.pending.set(target.key, target.provider);
			void this.load(target);
		}
	}

	private async load({ key, provider, id, thumbnail }: Target) {
		const preview = await loadLibraryThumbnail({ source: provider, id }, thumbnail).catch(
			() => null
		);
		if (this.cache.size === cacheLimit) {
			const oldest = this.cache.keys().next().value;
			if (oldest !== undefined) this.cache.delete(oldest);
		}
		this.cache.set(key, preview);
		if ([...this.nearby].some((target) => target.key === key)) {
			this.images.set(key, preview);
		}
		this.pending.delete(key);
		this.pump();
	}
}
