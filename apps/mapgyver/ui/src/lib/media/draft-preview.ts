import { invoke } from '@tauri-apps/api/core';

const plugin = 'plugin:mapgyver-media-preview|';

// Decode only the renderer's JPEGs. Never sample the desktop, UI or a URL
// returned by a package. The displayed sheet is exactly what review sends.
export async function draftPreview(
	request: { media: string; guard: unknown; proposal: unknown; frames: number[] },
	signal: AbortSignal,
	progress: (done: number, frame: number, image: string) => void
) {
	signal.throwIfAborted();
	const id = crypto.randomUUID();
	const cancel = () => {
		void invoke(plugin + 'cancel_stage', { id }).catch(() => undefined);
	};
	signal.addEventListener('abort', cancel, { once: true });
	try {
		const data: string[] = [];
		if (
			!request.frames.length ||
			request.frames.length > 8 ||
			request.frames.some(
				(n, i) => !Number.isSafeInteger(n) || n < 0 || (i > 0 && n <= request.frames[i - 1])
			)
		)
			throw Error('Invalid preview frames.');
		// A small first batch gives immediate visual feedback. Keep later frames
		// together to share the native render setup. No partial sheet can be sent.
		for (const end of [1, 4, 8]) {
			if (data.length === request.frames.length) break;
			const frames = request.frames.slice(data.length, end);
			const chunk = await invoke<string[]>(plugin + 'stage_frames', {
				request: { ...request, frames, id }
			});
			signal.throwIfAborted();
			if (chunk.length !== frames.length) throw Error('Missing preview frames.');
			data.push(...chunk);
			progress(data.length, frames.at(-1)!, 'data:image/jpeg;base64,' + chunk.at(-1));
		}
		const images = await Promise.all(
			data.map(async (encoded) => {
				const image = new Image();
				image.src = 'data:image/jpeg;base64,' + encoded;
				await image.decode();
				return image;
			})
		);
		signal.throwIfAborted();
		const canvas = document.createElement('canvas');
		const ctx = canvas.getContext('2d');
		if (!ctx) throw Error('Unable to prepare review images.');
		const { naturalWidth: w, naturalHeight: h } = images[0];
		const cols = Math.min(images.length, w >= h ? 2 : 4);
		const rows = Math.ceil(images.length / cols);
		const caption = 24;
		const scale = Math.min(1, 1024 / (cols * w), (1024 / rows - caption) / h);
		const width = Math.max(1, Math.floor(w * scale)),
			height = Math.max(1, Math.floor(h * scale));
		canvas.width = cols * width;
		canvas.height = rows * (height + caption);
		ctx.fillStyle = '#11161c';
		ctx.fillRect(0, 0, canvas.width, canvas.height);
		ctx.fillStyle = '#f0f3f6';
		ctx.font = 'bold 15px sans-serif';
		for (const [i, image] of images.entries()) {
			const x = (i % cols) * width,
				y = Math.floor(i / cols) * (height + caption);
			ctx.drawImage(image, x, y, width, height);
			ctx.fillText('Frame ' + request.frames[i], x + 6, y + height + 17);
		}
		for (const quality of [0.9, 0.75, 0.55]) {
			const url = canvas.toDataURL('image/jpeg', quality);
			if (url.startsWith('data:image/jpeg;base64,') && url.length < (512 * 1024 * 4) / 3)
				return url;
		}
		throw Error('This sheet exceeds the review image budget.');
	} finally {
		signal.removeEventListener('abort', cancel);
	}
}
