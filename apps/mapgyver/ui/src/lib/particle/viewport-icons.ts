// Shared axes and filled 16 × 16 glyphs for the viewport controls.
export const axisColors = ['#ff827d', '#a8e77d', '#8dbaff'];

export const viewportIcons = {
	move: 'M8 0 11.5 3.5H9.25v3.25h3.25V4.5L16 8l-3.5 3.5V9.25H9.25v3.25h2.25L8 16l-3.5-3.5h2.25V9.25H3.5v2.25L0 8l3.5-3.5v2.25h3.25V3.5H4.5Z',
	rotate: 'M13 1v2.27A6.5 6.5 0 1 0 14.5 10h-2.36a4.25 4.25 0 1 1-1.08-5H8.5v2.25h6.75V1Z',
	scale: 'M15 1v6.25l-2.27-2.27-7.75 7.75L7.25 15H1V8.75l2.27 2.27 7.75-7.75L8.75 1Z',
	linkCamera:
		'M9.6 1.8a3.3 3.3 0 0 1 4.7 4.7l-2.1 2.1-1.3-1.3L13 5.2a1.5 1.5 0 0 0-2.1-2.1L8.8 5.2 7.5 3.9Zm-5.8 5.6 1.3 1.3L3 10.8a1.5 1.5 0 0 0 2.1 2.1l2.1-2.1 1.3 1.3-2.1 2.1a3.3 3.3 0 0 1-4.7-4.7Zm.9 2.6 5.3-5.3 1.3 1.3L6 11.3Z',
	frame: 'M1 1h5v2H3v3H1Zm9 0h5v5h-2V3h-3ZM1 10h2v3h3v2H1Zm12 0h2v5h-5v-2h3ZM6 6h4v4H6Z',
	home: 'M8 .7 16 7H14v8H9.7v-4.5H6.3V15H2V7H0Z',
	camera:
		'M2.5 3.5h7A1.5 1.5 0 0 1 11 5v1l4-2v8l-4-2v1a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 1 11V5a1.5 1.5 0 0 1 1.5-1.5Z',
	cameraPreview:
		'M8 2C4.5 2 1.5 4.5 0 8c1.5 3.5 4.5 6 8 6s6.5-2.5 8-6c-1.5-3.5-4.5-6-8-6Zm0 2.5A3.5 3.5 0 1 1 8 11.5a3.5 3.5 0 0 1 0-7ZM8 6a2 2 0 1 0 0 4 2 2 0 0 0 0-4Z',
	guides:
		'M1 1h4v4H1Zm5 0h4v4H6Zm5 0h4v4h-4ZM1 6h4v4H1Zm5 0h4v4H6Zm5 0h4v4h-4ZM1 11h4v4H1Zm5 0h4v4H6Zm5 0h4v4h-4Z',
	direction: 'M2 5h12l-6 7Z',
	flip: 'M11 1l4 4-4 4V6H1V4h10ZM5 15l-4-4 4-4v3h10v2H5Z'
} as const;
