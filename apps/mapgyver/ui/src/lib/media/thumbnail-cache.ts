export type CachedThumbnail = { revision: string; image: Blob };

// Keep one still per project and media in the local workbench profile.
let database: Promise<IDBDatabase | null> | undefined;

function openCache() {
	return (database ??= new Promise<IDBDatabase | null>((resolve) => {
		if (!globalThis.indexedDB) return resolve(null);
		const request = indexedDB.open('mapgyver-media-thumbnails', 1);
		request.onupgradeneeded = () => request.result.createObjectStore('stills');
		request.onsuccess = () => resolve(request.result);
		request.onerror = request.onblocked = () => resolve(null);
	}).catch(() => null));
}

export async function readThumbnail(
	project: string,
	media: string
): Promise<CachedThumbnail | null> {
	const db = await openCache();
	if (!db) return null;
	return new Promise<CachedThumbnail | null>((resolve) => {
		const request = db.transaction('stills').objectStore('stills').get([project, media]);
		request.onsuccess = () => resolve(request.result ?? null);
		request.onerror = () => resolve(null);
	}).catch(() => null);
}

export async function saveThumbnail(project: string, media: string, still: CachedThumbnail) {
	const db = await openCache();
	if (!db) return;
	await new Promise<void>((resolve) => {
		const transaction = db.transaction('stills', 'readwrite');
		const done = () => resolve();
		transaction.oncomplete = transaction.onabort = done;
		transaction.objectStore('stills').put(still, [project, media]);
	}).catch(() => {
		// Storage is optional. The workbench can still display the still in memory.
	});
}
