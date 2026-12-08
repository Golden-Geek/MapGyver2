import assert from 'node:assert/strict';
import { test } from 'node:test';
import { cellExtent } from '../rect-presentation.ts';
import type { MatrixLayoutCell } from '../../media/generated/MatrixLayoutCell';

const cell = (size: { width: number; height: number } | null): MatrixLayoutCell => ({
	label: 'Cell',
	preview: { kind: 'MatrixCell', media: 'matrix', cell: 'cell' },
	view: {
		audio_only: false,
		cell: {
			id: 'cell',
			media: null,
			layer: 'layer',
			definition: {
				application: 'application',
				transition: null,
				column: 'column',
				source: null,
				settings: { position: [0, 0], size, fit_mode: 'Fit', opacity: 1, enabled: false, extend: 0 }
			}
		},
		source_label: null,
		source_preview: null,
		source_video: null,
		source_missing: false
	}
});

test('Cell bounds follow the Layer canvas while authored Size stays independent', () => {
	const old = { width: 8, height: 4 },
		fresh = { width: 16, height: 9 },
		fixed = { width: 12, height: 12 };
	assert.deepEqual(cellExtent(cell(null), old), old);
	assert.deepEqual(cellExtent(cell(null), fresh), fresh);
	assert.deepEqual(cellExtent(cell(fixed), fresh), fixed);
	assert.equal(cellExtent(cell(null), null), null);
});
