import type { UiNodeDto } from 'golden_ui';

// Start at a declared collection. In a grouped collection, only the row roots
// are user items. Stop there, before any nested fields or subcollections.
export function authoredRows(parent: UiNodeDto, children: (node: UiNodeDto) => UiNodeDto[]) {
	const rows: { node: UiNodeDto; folders: UiNodeDto[] }[] = [];
	function visit(owner: UiNodeDto, folders: UiNodeDto[]) {
		for (const node of children(owner)) {
			if (node.node_type === 'folder' && node.user_role === 'regular')
				visit(node, [...folders, node]);
			else rows.push({ node, folders });
		}
	}
	visit(parent, []);
	return rows;
}
