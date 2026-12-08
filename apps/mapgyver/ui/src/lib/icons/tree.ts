import { appState, type NodeIconSet } from 'golden_ui';
import folder from 'golden_ui/style/icons/node/folder.svg';
import application from 'golden_ui/style/icons/settings.svg';
import screen from './screen.svg';
import surface from './surface.svg';
import mask from '../screens/icons/mask.svg';
import media from './nodes/media.svg';
import picture from './nodes/picture.svg';
import solidColor from './nodes/solid_color.svg';
import sharedTexture from './nodes/shared_texture.svg';
import composition from './nodes/composition.svg';
import matrix from './nodes/matrix.svg';
import video from './nodes/video.svg';
import { mediaIconKind } from './media-kind';
import channel from './channel.svg';
import reference from 'golden_ui/style/icons/parameter/reference.svg';
import shader from 'golden_ui/style/icons/node/script.svg';

export const mediaIcons = {
	Reference: reference,
	Picture: picture,
	SolidColor: solidColor,
	SharedTexture: sharedTexture,
	Ndi: sharedTexture,
	Omt: sharedTexture,
	Composition: composition,
	Matrix: matrix,
	Video: video,
	Shader: media,
	Web: media,
	KinectV2: video,
	Webcam: video,
	Media: media
};
export const panelIcons = { media, screen, surface, composition, matrix };
export const treeIcons: NodeIconSet = {
	resolve: (node) => {
		const kind = mediaIconKind(node, (id) => appState.session?.getNodeData(id));
		return kind ? mediaIcons[kind] : null;
	},
	nodeTypes: {
		'mapgyver.media.solid_color': mediaIcons.SolidColor,
		'mapgyver.media.picture': mediaIcons.Picture,
		'mapgyver.media.video': mediaIcons.Video,
		'mapgyver.media.shader': mediaIcons.Shader,
		'mapgyver.media.web': mediaIcons.Web,
		'mapgyver.media.kinect_v2': mediaIcons.KinectV2,
		'mapgyver.media.webcam': mediaIcons.Webcam,
		'mapgyver.media.shared_texture': mediaIcons.SharedTexture,
		'mapgyver.media.ndi': mediaIcons.Ndi,
		'mapgyver.media.omt': mediaIcons.Omt,
		'mapgyver.media.composition': mediaIcons.Composition,
		'mapgyver.media.matrix': mediaIcons.Matrix,
		'mapgyver.media.folder': folder,
		'mapgyver.media': media,
		'mapgyver.media.fx': shader,
		'mapgyver.media.fx.shader': shader,
		'mapgyver.media.reference': reference,
		'mapgyver.media.channel': channel,
		'mapgyver.media.reference.output': channel,
		'mapgyver.screen': screen,
		'mapgyver.surface': surface,
		'mapgyver.screen.mask': mask,
		'mapgyver.app_control': application
	}
};
