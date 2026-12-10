// Follow ordinary Golden schema folders to find a particle parameter.
export const directChildren = (nodes, owner) =>
	nodes.filter(({ node_id }) => owner?.children?.includes(node_id));
export const parameterChildren = (nodes, owner) =>
	directChildren(nodes, owner).flatMap((node) =>
		node.node_type === 'folder' ? directChildren(nodes, node) : [node]
	);
export const leafName = (node) => node.decl_id.split('/').at(-1);
export function particleChild(nodes, owner, key) {
	const entries = parameterChildren(nodes, owner);
	return (
		entries.find((node) => node.decl_id === key) ?? entries.find((node) => leafName(node) === key)
	);
}
