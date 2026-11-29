export async function createPortableDerivedSources(edit, sources, extent) {
	const create = async (media_kind) => {
		const { reference } = await edit({
			kind: 'CreateMedia',
			media_kind,
			label: `Portable ${media_kind}`
		});
		await edit({
			kind: 'ConfigureMediaResolution',
			media: reference.media,
			size: { kind: 'Fixed', extent }
		});
		return reference;
	};
	const composition = await create('Composition');
	await edit({
		kind: 'Composition',
		reference: composition,
		edit: { kind: 'AddInstances', sources }
	});
	const matrix = await create('Matrix');
	const matrixEdit = (operation) => edit({ kind: 'Matrix', media: matrix.media, edit: operation });
	const {
		items: [row]
	} = await matrixEdit({ kind: 'AddLayers', parent: null, count: 1 });
	const {
		columns: [column]
	} = await matrixEdit({ kind: 'AddColumns', parent: null, count: 1 });
	await matrixEdit({
		kind: 'ConfigureLayer',
		layer: row.id,
		settings: { position: [0, 0], size: extent }
	});
	await matrixEdit({
		kind: 'SetCells',
		assignments: [{ layer: row.id, column, source: composition }]
	});
	await matrixEdit({ kind: 'LaunchColumn', column, mode: 'Cut' });
	return { composition, matrix };
}
