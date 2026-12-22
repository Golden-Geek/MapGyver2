// Dialog-local artwork. Only the displayed JPEG and its directions are
// attached to a request. Never pass filenames, original bytes or image metadata.
import type { Frame } from './frame-guides';
export type Point = [number, number];
export type Mark = {
	slot?: number;
	depth?: number;
	kind: 'pen' | 'block' | 'arrow';
	points: Point[];
	color: string;
	label: string;
};
export type Reference = {
	frame?: Frame;
	base: HTMLCanvasElement;
	marks: Mark[];
	redo: Mark[];
	jpeg: string;
	caption: string;
	includeMarks?: boolean;
	at?: number;
};
export function point(
	x: number,
	y: number,
	rect: Pick<DOMRect, 'left' | 'top' | 'width' | 'height'>
): Point {
	const clamp = (n: number) => Math.min(1, Math.max(0, n));
	return [clamp((x - rect.left) / rect.width), clamp((y - rect.top) / rect.height)];
}
export function dimensions(w: number, h: number) {
	if (!Number.isFinite(w) || !Number.isFinite(h) || w <= 0 || h <= 0)
		throw Error('Choose a valid frame size.');
	const scale = 1024 / Math.max(w, h);
	return [Math.max(1, Math.round(w * scale)), Math.max(1, Math.round(h * scale))] as const;
}
export function render(canvas: HTMLCanvasElement, base: HTMLCanvasElement, marks: Mark[]) {
	const { width: w, height: h } = base;
	canvas.width = w;
	canvas.height = h;
	const ctx = canvas.getContext('2d')!;
	ctx.drawImage(base, 0, 0);
	ctx.lineCap = 'round';
	ctx.lineJoin = 'round';
	const scale = Math.max(w, h) / 1024;
	for (const mark of marks) {
		const [x, y] = mark.points[0];
		const [u, v] = mark.points[mark.points.length - 1];
		const a = x * w,
			b = y * h,
			c = u * w,
			d = v * h;
		ctx.fillStyle = ctx.strokeStyle = mark.color;
		ctx.lineWidth = 5 * scale;
		ctx.beginPath();
		if (mark.kind === 'block') {
			ctx.globalAlpha = 0.36;
			ctx.fillRect(a, b, c - a, d - b);
			ctx.globalAlpha = 1;
			ctx.rect(a, b, c - a, d - b);
		} else if (mark.kind === 'arrow') {
			const angle = Math.atan2(d - b, c - a);
			const radius = Math.min(28 * scale, Math.hypot(c - a, d - b) * 0.45);
			ctx.moveTo(a, b);
			ctx.lineTo(c, d);
			for (const offset of [-0.5, 0.5]) {
				ctx.moveTo(c, d);
				ctx.lineTo(c - radius * Math.cos(angle + offset), d - radius * Math.sin(angle + offset));
			}
		} else {
			ctx.moveTo(a, b);
			for (const [px, py] of mark.points) ctx.lineTo(px * w, py * h);
			if (mark.points.length === 1) {
				ctx.arc(a, b, ctx.lineWidth / 2, 0, 2 * Math.PI);
				ctx.fill();
				continue;
			}
		}
		ctx.stroke();
		if (mark.label) {
			const size = Math.min(26 * scale, h * 0.15);
			ctx.font = 'bold ' + size + 'px sans-serif';
			ctx.textBaseline = 'middle';
			const span = Math.min(w, ctx.measureText(mark.label).width + 16 * scale);
			const left = Math.max(0, Math.min(w - span, mark.kind === 'block' ? Math.min(a, c) : a));
			const top = Math.max(0, Math.min(h - size * 1.5, mark.kind === 'block' ? Math.min(b, d) : b));
			ctx.fillStyle = '#111827';
			ctx.fillRect(left, top, span, size * 1.5);
			ctx.fillStyle = '#ffffff';
			ctx.fillText(mark.label, left + 8 * scale, top + size * 0.8, Math.max(1, span - 16 * scale));
		}
	}
}
export function flatten(base: HTMLCanvasElement, marks: Mark[]) {
	const canvas = document.createElement('canvas');
	render(canvas, base, marks);
	for (const quality of [0.94, 0.85, 0.7, 0.5]) {
		const url = canvas.toDataURL('image/jpeg', quality);
		if (url.startsWith('data:image/jpeg;base64,') && url.length < (512 * 1024 * 4) / 3) return url;
	}
	throw Error('Could not fit this image into a JPEG for the selected provider.');
}
export function sheet(w: number, h: number, image?: ImageBitmap | HTMLImageElement): Reference {
	const base = document.createElement('canvas');
	[base.width, base.height] = dimensions(w, h);
	const ctx = base.getContext('2d')!;
	ctx.fillStyle = 'white';
	ctx.fillRect(0, 0, base.width, base.height);
	if (image) ctx.drawImage(image, 0, 0, base.width, base.height);
	return { base, marks: [], redo: [], jpeg: flatten(base, []), caption: '' };
}
export async function picture(file: File) {
	// Decode local raster formats only. Never fetch linked content or decode SVG.
	const bytes = new Uint8Array(await file.slice(0, 12).arrayBuffer());
	const magic = (...prefix: number[]) => prefix.every((v, i) => bytes[i] === v);
	if (
		!magic(255, 216, 255) &&
		!magic(137, 80, 78, 71, 13, 10, 26, 10) &&
		!(magic(82, 73, 70, 70) && String.fromCharCode(...bytes.slice(8)) === 'WEBP')
	)
		throw Error('Choose a PNG, JPEG or WebP picture.');
	const image = await createImageBitmap(file, { imageOrientation: 'from-image' });
	try {
		return sheet(image.width, image.height, image);
	} finally {
		image.close();
	}
}
// Use the very same caption for the disclosure and the provider. Pen
// strokes remain raster-only. Other tools have meaningful endpoints.
export function outgoingCaption(entry: Reference) {
	const { caption, marks, includeMarks } = entry;
	if (includeMarks === false) return caption;
	const coords = (p: Point) => p.map((n) => Number(n.toFixed(4))).join(',');
	const notes = marks
		.filter((m) => m.kind === 'arrow' || m.kind === 'block')
		.map((m) => {
			const color = [1, 3, 5].map((i) =>
				Number((parseInt(m.color.slice(i, i + 2), 16) / 255).toFixed(4))
			);
			const target = m.slot == null ? undefined : entry.frame?.targets[m.slot];
			return (
				m.kind +
				(target
					? ' ' +
						(m.kind === 'arrow' ? 'move' : 'scale') +
						' @' +
						target.name +
						(m.kind === 'arrow' && m.depth != null && Number.isFinite(m.depth)
							? ' to camera depth ' + Number(m.depth.toFixed(5))
							: '')
					: '') +
				(m.label ? ' ' + JSON.stringify(m.label) : '') +
				' sRGB [' +
				color.join(',') +
				'] (' +
				coords(m.points[0]) +
				') to (' +
				coords(m.points.at(-1)!) +
				')'
			);
		});
	if (entry.frame) {
		const { eye, target, roll, fov } = entry.frame.guides;
		const vec = (v: readonly number[]) => v.map((n) => Number(n.toFixed(5))).join(',');
		notes.unshift(
			'Camera eye [' +
				vec(eye) +
				'], aim [' +
				vec(target) +
				'], vertical FOV ' +
				Number(fov.toFixed(4)) +
				' deg, roll ' +
				Number(roll.toFixed(4)) +
				' deg.'
		);
	}
	return !notes.length
		? caption
		: [caption.trim(), 'Marks (0–1 from top left)', ...notes].filter(Boolean).join('\n');
}
export function attachments(entries: Reference[]) {
	return {
		reviewImages: entries.map((e) => e.jpeg.split(',')[1]),
		metadata: entries.length
			? {
					references: entries.map((entry) => ({
						caption: outgoingCaption(entry),
						...(entry.at != null && { at: entry.at })
					}))
				}
			: {}
	};
}
