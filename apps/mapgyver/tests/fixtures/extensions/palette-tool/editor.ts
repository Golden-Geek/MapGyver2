import type { ExtensionViewAction, ExtensionViewRenderer } from '@golden/sdk';

const render: ExtensionViewRenderer = () => 'Choose a color';
export default render;

export const action: ExtensionViewAction<
	{
		operations: string[];
	},
	{
		changes: {
			kind: 'set';
			at: { handle: string; fields: string[] };
			value: { kind: 'color'; value: number[] };
		}[];
	}
> = ({ id, input }) => {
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
