export const parameterControlType = 'mapgyver.app_control.osc_action';

export function child(nodes, parent, declaration) {
	return nodes.find(
		(node) => parent.children.includes(node.node_id) && node.decl_id === declaration
	);
}

export async function createParameterControl(intent, nodes, owner, initial = {}) {
	const app = child(
		nodes,
		nodes.find((node) => node.uuid === owner),
		'app_control'
	);
	await intent({
		kind: 'createUserItem',
		parent: app.node_id,
		node_type: parameterControlType,
		label: null,
		initial_params: Object.entries(initial).map(([name, value]) => ({
			decl_id: `parameters/${name}`,
			value
		}))
	});
}

// Fixtures for late startup also exercise projects authored before the target picker existed.
export function legacyControl(intent, nodes, owner, target, address, tags, operation) {
	return createParameterControl(intent, nodes, owner, {
		target: { Enum: target.kind },
		...(target.group ? { group: { Reference: { uuid: target.group } } } : {}),
		path: { Str: address },
		tags: { Str: tags },
		operation: { Enum: operation.kind },
		...(operation.values ? { values: { Str: JSON.stringify(operation.values) } } : {}),
		...(operation.duration_ms ? { duration: { Float: operation.duration_ms } } : {}),
		...(operation.easing ? { easing: { Enum: operation.easing } } : {}),
		...(operation.scope ? { scope: { Enum: operation.scope } } : {})
	});
}
