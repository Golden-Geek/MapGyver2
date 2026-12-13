import { getContext, setContext } from 'svelte';

const key = Symbol('thumbnail-size');
const storageKey = 'mapgyver.thumbnail-size';
export const minThumbnailSize = 96;
export const maxThumbnailSize = 288;

export function provideThumbnailSize() {
	let size = $state(160);
	try {
		const saved = Number(globalThis.localStorage?.getItem(storageKey));
		if (saved >= minThumbnailSize && saved <= maxThumbnailSize) size = saved;
	} catch {
		// The slider still works when storage is unavailable.
	}
	const setting = {
		get size() {
			return size;
		},
		set size(value: number) {
			size = value;
			try {
				globalThis.localStorage?.setItem(storageKey, String(value));
			} catch {
				// Keep the new size for the current workbench session.
			}
		}
	};
	return setContext(key, setting);
}

export const useThumbnailSize = () => getContext<ReturnType<typeof provideThumbnailSize>>(key);
