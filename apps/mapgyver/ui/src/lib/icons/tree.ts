import { appState, type NodeIconSet } from 'golden_ui';
import trigger from 'golden_ui/style/icons/parameter/trigger.svg';
import preset from 'golden_ui/style/icons/node/preset.svg';
import curve from './nodes/curve-layer.svg';
import audio from './nodes/audio-layer.svg';
import sequence from './nodes/sequence.svg';
import folder from 'golden_ui/style/icons/node/folder.svg';
import application from 'golden_ui/style/icons/settings.svg';
import screen from './screen.svg';
import surface from './surface.svg';
import mask from '../screens/icons/mask.svg';
import media from './nodes/media.svg';
import picture from './nodes/picture.svg';
import solidColor from './nodes/solid_color.svg';
import text from './nodes/text.svg';
import sharedTexture from './nodes/shared_texture.svg';
import ndi from './nodes/ndi.svg';
import omt from './nodes/omt.png';
import composition from './nodes/composition.svg';
import matrix from './nodes/matrix.svg';
import video from './nodes/video.svg';
import webcam from './nodes/webcam.svg';
import recorder from './nodes/recorder.svg';
import { extensionMediaIcon, mediaIconKind } from './media-kind';
import { mediaManagerNode } from '../media/add-menu';
import channel from './channel.svg';
import reference from 'golden_ui/style/icons/parameter/reference.svg';
import shader from './nodes/shader.svg';
import particle from './nodes/particle.svg';
import web from './nodes/web.svg';
import { particleNodeIcons, resolveParticleIcon } from './particle';
import { fxNodeIcons } from './fx';

export const mediaIcons = {
	Reference: reference,
	Picture: picture,
	SolidColor: solidColor,
	Extension: media,
	Text: text,
	SharedTexture: sharedTexture,
	Ndi: ndi,
	Omt: omt,
	Composition: composition,
	Matrix: matrix,
	Sequence: sequence,
	Video: video,
	Shader: shader,
	ParticleSystem: particle,
	Web: web,
	KinectV2: video,
	Webcam: webcam,
	Media: media
};
export const panelIcons = { media, screen, surface, recorder };
export const treeIcons: NodeIconSet = {
	resolve: (node) => {
		const session = appState.session;
		const lookup = (id: number) => session?.getNodeData(id);
		const particle = resolveParticleIcon(node, lookup);
		if (particle) return particle;
		const kind = mediaIconKind(node, lookup);
		if (kind === 'Extension') {
			return extensionMediaIcon(node, lookup, mediaManagerNode(session)) ?? mediaIcons.Extension;
		}
		return kind ? mediaIcons[kind] : null;
	},
	categories: {
		Files: folder,
		Generators: solidColor,
		Inputs: webcam,
		Compositing: composition,
		Simulation: particle
	},
	nodeTypes: {
		...particleNodeIcons,
		...fxNodeIcons,
		'golden.timeline.sequence': sequence,
		'golden.timeline.cues': folder,
		'golden.timeline.group': folder,
		'golden.timeline.curve': curve,
		'golden.timeline.triggers': trigger,
		'golden.timeline.trigger': trigger,
		'golden.timeline.audio': audio,
		'mapgyver.sequence.audio_layer': audio,
		'mapgyver.sequence.audio_block': audio,
		'golden.timeline.video': video,
		'mapgyver.sequence.media_layer': media,
		'mapgyver.sequence.golden_preset_layer': preset,
		'mapgyver.sequence.golden_preset_block': preset,
		'mapgyver.media.solid_color': mediaIcons.SolidColor,
		'mapgyver.media.text': mediaIcons.Text,
		'mapgyver.media.picture': mediaIcons.Picture,
		'mapgyver.media.video': mediaIcons.Video,
		'mapgyver.media.shader': mediaIcons.Shader,
		'mapgyver.media.particle_system': particle,
		'mapgyver.media.web': mediaIcons.Web,
		'mapgyver.media.kinect_v2': mediaIcons.KinectV2,
		'mapgyver.media.webcam': mediaIcons.Webcam,
		'mapgyver.media.shared_texture': mediaIcons.SharedTexture,
		'mapgyver.media.ndi': mediaIcons.Ndi,
		'mapgyver.media.omt': mediaIcons.Omt,
		'mapgyver.media.composition': mediaIcons.Composition,
		'mapgyver.media.matrix': mediaIcons.Matrix,
		'mapgyver.media.sequence': mediaIcons.Sequence,
		'mapgyver.media.folder': folder,
		'mapgyver.particle.folder': folder,
		'mapgyver.particle.particles': particle,
		'mapgyver.media': media,
		'mapgyver.media.reference': reference,
		'mapgyver.media.channel': channel,
		'mapgyver.media.reference.output': channel,
		'mapgyver.screen': screen,
		'mapgyver.surface': surface,
		'mapgyver.screen.mask': mask,
		'mapgyver.app_control': application,
		'mapgyver.recorder': recorder,
		'mapgyver.recorder.track': video
	}
};
