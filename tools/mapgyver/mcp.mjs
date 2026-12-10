import { serve } from '../../golden/tools/mcp/server.mjs';

await serve({
	name: 'mapgyver',
	port: 7011,
	register({ tool, host, z }) {
		async function mediaEdit(payload, signal) {
			const ack = await host.intent(
				{
					kind: 'invokeAppOperation',
					namespace: 'mapgyver.media',
					operation: 'edit',
					payload
				},
				signal
			);
			return ack.result.value;
		}

		tool(
			'mapgyver_list_media',
			'List authored media IDs, kinds, labels and channel references.',
			{
				offset: z.int().nonnegative().default(0),
				limit: z.int().min(1).max(100).default(25)
			},
			true,
			async ({ offset, limit }, signal) => {
				const { snapshot } = await mediaEdit({ kind: 'InspectManager' }, signal);
				return {
					total: snapshot.media.length,
					media: snapshot.media
						.slice(offset, offset + limit)
						.map(({ id, media_kind, label, channels }) => ({
							id,
							media_kind,
							label,
							channels: channels.map(({ reference, label }) => ({ reference, label }))
						}))
				};
			}
		);
		tool(
			'mapgyver_create_media',
			'Create media in the active project. Returns the authored identity for subsequent tools.',
			{
				media_kind: z
					.string()
					.min(1)
					.describe(
						'MapGyver media kind, e.g. Matrix, Composition, Sequence, SolidColor, Picture or Video.'
					),
				label: z.string().optional(),
				folder: z
					.uuid()
					.optional()
					.describe('Parent Media folder UUID. Defaults to the Medias manager.')
			},
			false,
			({ media_kind, label, folder }, signal) =>
				mediaEdit(
					{ kind: folder ? 'CreateMediaInFolder' : 'CreateMedia', folder, media_kind, label },
					signal
				)
		);
		tool(
			'mapgyver_inspect_matrix',
			'Inspect a window of Matrix rows, columns, cells and playback state. Use the Matrix media UUID returned by create or list.',
			{
				media: z.uuid(),
				row_start: z.uint32().default(0),
				row_count: z.int().min(1).max(64).default(8),
				axis_start: z.uint32().default(0),
				axis_count: z.int().min(1).max(64).default(8)
			},
			true,
			async ({ media, ...viewport }, signal) => {
				const { page } = await mediaEdit(
					{ kind: 'InspectMatrixEditor', query: { selected: media, viewport } },
					signal
				);
				if (page.media !== media || !page.snapshot)
					throw new Error(`No Matrix media with UUID ${media} in the active project`);
				return page.snapshot;
			}
		);
	}
});
