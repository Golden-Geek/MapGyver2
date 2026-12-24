import type { ExtensionViewAction, ExtensionViewRenderer } from '@golden/sdk';

const render: ExtensionViewRenderer = () => 'Add a knob linked to the source exposure.';
export default render;

type Address = { handle: string; fields: string[] };
type Change =
	| { kind: 'create'; handle: string; parent: Address; branch: 'row'; label: string }
	| { kind: 'bind'; anchor: Address; member: Address };

export const action: ExtensionViewAction<
	{
		operations: string[];
		items: { handle: string; root?: string }[];
	},
	{ changes: Change[] }
> = ({ id, input }) => {
	if (id !== 'add-knob' || !input.operations.includes('bind'))
		throw new Error('Linked exposure knobs are unavailable');
	const clip = input.items.find((item) => item.root === 'clip');
	if (!clip) throw new Error('Add an exposure clip first');
	return {
		changes: [
			{
				kind: 'bind',
				anchor: { handle: 'settings', fields: ['exposure'] },
				member: { handle: 'new-knob', fields: ['gain'] }
			},
			{
				kind: 'create',
				handle: 'new-knob',
				parent: { handle: clip.handle, fields: ['knobs'] },
				branch: 'row',
				label: 'Exposure knob'
			}
		]
	};
};
