import { channelOwner } from './hierarchy';
import { appState, registerNodeContextMenuContributor } from 'golden_ui';
import { sendPatchMetaIntent } from 'golden_ui/store/ui-intents';
import { invokeMediaEdit } from './operations';
import type { ChannelMoveDirection } from './generated/ChannelMoveDirection';
import { openParticleEditor, sceneOf } from '../particle/scene';

export function registerMediaContextMenus() {
	registerNodeContextMenuContributor('mapgyver.particle-editor', {
		match: ({ node }) => !!appState.session && !!sceneOf(appState.session, node),
		items: ({ node, session, closeMenu }) => [
			{
				id: 'open-particle-editor',
				label: 'Open Particle Editor',
				action: () => {
					closeMenu();
					if (session === appState.session && session) openParticleEditor(session, node);
				}
			}
		]
	});
	registerNodeContextMenuContributor('mapgyver.media-enabled', {
		match: ({ node }) =>
			node.meta.can_be_disabled &&
			['mapgyver.media', 'mapgyver.media.reference'].includes(node.node_type),
		items: ({ node, session, closeMenu }) => {
			const generation = session?.snapshotGeneration;
			return [
				{
					id: 'mapgyver-media-enabled',
					label: node.meta.enabled ? 'Disable' : 'Enable',
					disabled:
						session?.status !== 'connected' ||
						session.loading.visible ||
						session.hasActiveEditSession,
					action: () => {
						closeMenu();
						if (
							!session ||
							appState.session !== session ||
							session.status !== 'connected' ||
							session.loading.visible ||
							session.hasActiveEditSession ||
							session.snapshotGeneration !== generation ||
							session.getNodeData(node.node_id)?.uuid !== node.uuid
						)
							return;
						void sendPatchMetaIntent(node.node_id, { enabled: !node.meta.enabled }).catch((error) =>
							console.error('Media enable edit rejected', error)
						);
					}
				}
			];
		}
	});
	registerNodeContextMenuContributor('mapgyver.channel-order', {
		match: ({ node }) => node.node_type === 'mapgyver.media.channel',
		items: ({ node, parentNode, session, closeMenu }) => {
			if (
				!parentNode?.creatable_user_items?.some(
					(item) => item.node_type === 'mapgyver.media.channel'
				)
			)
				return [];
			const media = channelOwner(session, node);
			if (!media) return [];
			const reference = { media: media.uuid, channel: node.uuid };
			const generation = session?.snapshotGeneration;
			const move = (direction: ChannelMoveDirection) => {
				closeMenu();
				if (
					!session ||
					appState.session !== session ||
					session.snapshotGeneration !== generation ||
					session.getNodeData(node.node_id)?.uuid !== node.uuid
				)
					return;
				void invokeMediaEdit(session, { kind: 'MoveChannel', reference, direction }).catch(
					(error) => console.error('Channel move rejected', error)
				);
			};
			return [
				{
					id: 'mapgyver-channel-earlier',
					label: 'Move earlier',
					disabled:
						session?.status !== 'connected' ||
						session.loading.visible ||
						session.hasActiveEditSession,
					action: () => move('Earlier')
				},
				{
					id: 'mapgyver-channel-later',
					label: 'Move later',
					disabled:
						session?.status !== 'connected' ||
						session.loading.visible ||
						session.hasActiveEditSession,
					action: () => move('Later')
				}
			];
		}
	});
}
