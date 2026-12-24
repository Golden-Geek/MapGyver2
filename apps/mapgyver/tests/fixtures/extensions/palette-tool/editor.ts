import type { ExtensionViewAction, ExtensionViewRenderer } from '@golden/sdk';

const render: ExtensionViewRenderer = () => 'Choose a color';
export default render;

type Address = { handle: string; fields: string[] };
type Change =
	| { kind: 'set'; at: Address; value: { kind: 'color'; value: number[] } }
	| { kind: 'bind'; anchor: Address; member: Address };

export const action: ExtensionViewAction<
	{
		operations: string[];
	},
	{
		changes: Change[];
	}
> = ({ id, input }) => {
	if (id === 'link-swatch' && input.operations.includes('bind'))
		return {
			changes: [
				{
					kind: 'bind',
					anchor: { handle: 'settings', fields: ['color'] },
					member: { handle: 'settings', fields: ['swatch'] }
				}
			]
		};
	if (id !== 'use-blue' || !input.operations.includes('set'))
		throw new Error('Unsupported palette action');
	return {
		changes: [
			{
				kind: 'set',
				at: { handle: 'settings', fields: ['color'] },
				value: { kind: 'color', value: [0, 0, 1, 1] }
			}
		]
	};
};
