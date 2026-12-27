import type { UiNodeDto } from 'golden_ui';

export function shaderPointerParameters(
	parameters: UiNodeDto | null | undefined,
	read: (id: number) => UiNodeDto | null | undefined
) {
	const fields = parameters?.children.map(read);
	const uniforms = fields?.find((node) => node?.decl_id === 'parameters/shader_uniforms');
	const smoothing = fields?.find((node) => node?.decl_id === 'parameters/shader_pointer_smoothing');
	const pending = [...(uniforms?.children ?? [])];
	let position: UiNodeDto | null = null;
	let origin: UiNodeDto | null = null;
	let buttons: UiNodeDto | null = null;
	while (pending.length) {
		const node = read(pending.pop()!);
		if (node?.node_type === 'folder') pending.push(...node.children);
		if (node?.data.kind !== 'parameter') continue;
		const kind = node.data.param.value.kind;
		if (node.decl_id === 'parameters/shader_uniforms/pointerPosition' && kind === 'vec2')
			position = node;
		if (node.decl_id === 'parameters/shader_uniforms/pointerOrigin' && kind === 'vec2')
			origin = node;
		if (node.decl_id === 'parameters/shader_uniforms/pointerState' && kind === 'int')
			buttons = node;
	}
	return { position, origin, buttons, smoothing };
}
