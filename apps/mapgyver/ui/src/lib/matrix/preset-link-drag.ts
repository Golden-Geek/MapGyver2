import { registerNodeDropHandler } from 'golden_ui';
import { canEditParameterValue } from 'golden_ui/store/parameter-value-access';

export function registerMatrixPresetLinkDrop() {
	registerNodeDropHandler('mapgyver.matrix.preset-link', (source, target, session) => {
		const [column, preset] =
			source.node_type === 'mapgyver.matrix.column' ? [source, target] : [target, source];
		if (
			column.node_type !== 'mapgyver.matrix.column' ||
			preset.node_type !== 'preset' ||
			session.hasActiveEditSession
		)
			return null;

		const nodes = session.graph.state.nodesById;
		const folder = column.children
			.map((id) => nodes.get(id))
			.find((child) => child?.decl_id === 'preset_link');
		const parameter = folder?.children
			.map((id) => nodes.get(id))
			.find((child) => child?.decl_id === 'preset_link/preset');
		const value = parameter?.data.kind === 'parameter' ? parameter.data.param.value : null;
		if (!parameter || value?.kind !== 'reference' || !canEditParameterValue(parameter)) return null;
		return async () => {
			if (value.uuid === preset.uuid) return;
			await session.sendIntent({
				kind: 'setParam',
				node: parameter.node_id,
				value: { kind: 'reference', uuid: preset.uuid, relative_path_from_root: [] },
				behaviour: 'Append'
			});
		};
	});
}
