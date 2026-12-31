import type { UiCreatableUserItem } from 'golden_ui';
import type { MaskShape } from './generated/MaskShape';

export const maskType = 'mapgyver.screen.mask';
const shapes: MaskShape[] = ['Rectangle', 'Circle', 'Bezier'];

export function expandMaskItem(item: UiCreatableUserItem): UiCreatableUserItem[] {
	return item.node_type === maskType
		? shapes.map((shape) => ({
				...item,
				node_type: `${maskType}:${shape}`,
				label: `${shape} Mask`
			}))
		: [item];
}

export function maskItemShape(item: UiCreatableUserItem): MaskShape | undefined {
	return shapes.find((shape) => item.node_type === `${maskType}:${shape}`);
}
