import { channelOwner } from './media/hierarchy';
/** Presentation only: keep ordinary widgets and expose the fields relevant to this owner. */
import { appState, registerNodeInspectorMatcher, type UiNodeDto } from 'golden_ui';
import { COMMAND_PARAMETER_FIELDS } from './media/generated/command-fields';
import { ASSET_NODE_TYPE } from './media/generated/constants';
import { shaderPointerParameters } from './shader/pointer-parameters';
import {
	children,
	fieldForceType,
	fieldHasAxis,
	forceGroupType,
	opticalEmitterType,
	opticalForceType,
	particleParameterChildren,
	particleSettingsType,
	patternLayerType,
	patternType
} from './particle/scene';

function parent(node: UiNodeDto) {
	const session = appState.session;
	const id = session?.graph.state.parentById.get(node.node_id);
	return id == null ? null : session?.getNodeData(id);
}

function visible(child: UiNodeDto) {
	const folder = parent(child),
		owner = folder && parent(folder),
		session = appState.session;
	if (!folder || !owner || !session) return true;
	const field = child.decl_id.split('/').at(-1);
	function parameter(name: string) {
		for (const id of folder!.children) {
			const node = session!.getNodeData(id);
			if (node?.decl_id === `parameters/${name}` && node.data.kind === 'parameter')
				return node.data.param;
		}
		return null;
	}
	if (
		field === 'fit_mode' &&
		(owner.node_type === 'mapgyver.media' || owner.node_type === 'mapgyver.media.reference')
	) {
		return folder.children.some((id) => {
			const parameter = session.getNodeData(id);
			return parameter?.decl_id === 'parameters/resolution' && parameter.meta.enabled;
		});
	}
	function value(name: string) {
		return parameter(name)?.value ?? null;
	}
	function choice(name: string) {
		const current = value(name);
		return current?.kind === 'enum' ? current.value : null;
	}
	if (owner.node_type === 'mapgyver.app_control.osc_action' && field === 'target_parameter') {
		return !!choice('target_app');
	}
	if (owner.node_type === 'mapgyver.app_control') {
		if (field === 'app_file' || field === 'state') return true;
		if (['pre', 'post'].includes(field ?? '') && parent(owner)?.node_type === 'mapgyver.media')
			return false;
		const file = value('app_file');
		if (file?.kind !== 'file' || !file.value) return false;
		if (['sender', 'first_frame', 'timeout_ms'].includes(field ?? ''))
			return choice('readiness') === 'Spout';
		if (['initial_ms', 'maximum_ms'].includes(field ?? '')) {
			const enabled = value('restart_enabled');
			return enabled?.kind === 'bool' && enabled.value;
		}
		return true;
	}
	if (owner.node_type === ASSET_NODE_TYPE) return field === 'file';
	if (owner.node_type === 'mapgyver.screen.mask') {
		const shape = choice('shape');
		if (field === 'size') return shape === 'Rectangle';
		if (field === 'radius' || field === 'ellipse_scale') return shape === 'Circle';
		if (field === 'rotation') return shape !== 'Bezier';
		if (field === 'center') return shape !== 'Bezier';
	}
	if (owner.node_type === 'mapgyver.matrix.layer' || owner.node_type === 'mapgyver.matrix.cell') {
		if (field === 'auto_next_time_ms') return choice('auto_next') === 'Specific Time';
		if (field === 'auto_next_lead') return choice('auto_next') === 'End of Media';
	}
	if (owner.node_type === 'mapgyver.media.command') {
		if (field === 'command_kind' || field === 'trigger') return true;
		const key = choice('command_kind') as keyof typeof COMMAND_PARAMETER_FIELDS;
		const fields: readonly string[] = COMMAND_PARAMETER_FIELDS[key] ?? [];
		if (!fields.includes(field ?? '')) return false;
		if (field === 'project_path') return choice('locator_kind') === 'ProjectRelative';
		if (field === 'absolute_path') return choice('locator_kind') === 'Absolute';
		if (field === 'video_subtitle_stream') return choice('video_subtitle_track') === 'Embedded';
		if (field === 'video_subtitle_file') return choice('video_subtitle_track') === 'File';
		return true;
	}
	if (owner.node_type === 'mapgyver.screen') {
		if (field === 'target_kind' || field === 'anti_aliasing' || field === 'frame_rate_mode')
			return true;
		if (field === 'frames_per_second') return choice('frame_rate_mode') === 'Explicit';
		const target = choice('target_kind');
		if (target === 'Fullscreen') return field === 'display';
		if (target === 'Rectangle') return ['left', 'top', 'width', 'height'].includes(field ?? '');
		if (target === 'Shared Texture' || target === 'NDI' || target === 'OMT')
			return (
				['sender', 'width', 'height'].includes(field ?? '') ||
				(target === 'NDI' && field === 'ndi_audio')
			);
		return false;
	}
	if (owner.node_type === 'mapgyver.media') {
		if (field?.startsWith('video_')) {
			if (choice('media_kind') !== 'Video') return false;
			if (
				(field === 'video_start_ms' || field === 'video_end_ms') &&
				parent(owner)?.node_type === 'mapgyver.sequence.media_block'
			) {
				// Keep an authored or Alt-copied source crop editable. Otherwise the only
				// trim controls for clip-owned media are its generic Block Timing fields.
				return ['video_start_ms', 'video_end_ms'].some((key) => {
					const crop = value(key);
					return crop?.kind === 'float' && crop.value !== 0;
				});
			}
			return true;
		}
		if (field === 'media_kind') return false;
		return field !== 'empty_cell' || choice('media_kind') === 'Matrix';
	}
	if (owner.node_type !== 'mapgyver.media.channel') return true;
	if (field === 'source_kind') return false;
	const media = channelOwner(session, owner);
	const source = choice('source_kind');
	if (source === 'SolidColor') return field === 'rgba';
	if (source === 'Text')
		return [
			'text_content',
			'text_size',
			'text_h_anchor',
			'text_v_anchor',
			'text_position_offset',
			'rgba'
		].includes(field ?? '');
	if (source === 'Webcam') {
		if (field === 'webcam_device' || field === 'webcam_flip') return true;
		const device = choice('webcam_device');
		if (!device) return false;
		if (field === 'webcam_capture_mode') return true;
		if (
			!field?.startsWith('webcam_') ||
			child.data.kind !== 'parameter' ||
			!child.meta.can_be_disabled
		)
			return false;
		const camera = parameter('webcam_device')?.constraints.enum_options?.find(
			(option) => option.variant_id === device
		);
		return child.meta.enabled || camera?.tags?.includes(field) === true;
	}
	if (source === 'Shader') {
		if (field === 'shader_pointer_smoothing')
			return !!shaderPointerParameters(folder, (id) => session.getNodeData(id)).position;
		if (field === 'shader_textures') {
			return children(session, child).some(
				(slot) =>
					slot.meta.presentation?.show_in_inspector_content !== false &&
					shaderTextureIsEditable(slot, media)
			);
		}
		return (
			field === 'shader_uniforms' ||
			field === 'shader_input' ||
			field === (choice('shader_input') === 'File' ? 'shader_file' : 'shader_code')
		);
	}
	if (source === 'KinectV2') {
		if (field === 'kinect_mode') return true;
		switch (choice('kinect_mode')) {
			case 'RGB':
				return ['kinect_brightness', 'kinect_contrast', 'kinect_saturation'].includes(field ?? '');
			case 'Depth':
				return ['kinect_min_depth_mm', 'kinect_max_depth_mm', 'kinect_gradient'].includes(
					field ?? ''
				);
			case 'User Masks':
				return field === 'kinect_mask';
			default:
				return false;
		}
	}
	if (source === 'Web') {
		if (child.decl_id.startsWith('parameters/web_page/')) return true;
		if (field === 'web_url' || field === 'web_file')
			return field === (choice('web_input') === 'Local HTML' ? 'web_file' : 'web_url');
		return field?.startsWith('web_') === true;
	}
	if (source === 'Picture') return field === 'file';
	if (source === 'Video')
		return (
			field === 'file' ||
			field === 'video_loop_file' ||
			field === 'video_audio' ||
			field === 'video_subtitles'
		);
	if (source === 'SharedTexture' || source === 'Ndi' || source === 'Omt') {
		if (source === 'Ndi' && field === 'video_audio') return true;
		const parameters = media?.children
			.map((id) => session.getNodeData(id))
			.find((node) => node?.decl_id === 'parameters');
		const mode = parameters?.children
			.map((id) => session.getNodeData(id))
			.find((node) => node?.decl_id === 'parameters/sender_selection');
		const auto =
			mode?.data.kind === 'parameter' &&
			mode.data.param.value.kind === 'enum' &&
			mode.data.param.value.value === 'Auto';
		return (
			field ===
			(auto
				? 'sender_choice'
				: source === 'Ndi'
					? 'ndi_sender'
					: source === 'Omt'
						? 'omt_sender'
						: 'sender')
		);
	}
	if (source === 'Composition') return false;
	if (source === 'Matrix') {
		if (field === 'output_kind') return true;
		return choice('output_kind') !== 'Final' && field === 'output_item';
	}
	return false;
}

function shaderTextureIsEditable(slot: UiNodeDto, media: UiNodeDto | null | undefined) {
	return (
		slot.decl_id !== 'parameters/shader_textures/shader_texture_0' ||
		!media ||
		parent(media)?.node_type !== 'mapgyver.media.fx'
	);
}

export function registerParameterVisibility() {
	const projectionMode = (camera: UiNodeDto | null | undefined) => {
		const projection = camera?.children
			.map((id) => appState.session?.getNodeData(id))
			.find((node) => node?.decl_id === 'projection');
		const value = projection?.data.kind === 'parameter' ? projection.data.param.value : null;
		return value?.kind === 'enum' ? value.value : 'Standard';
	};
	registerNodeInspectorMatcher(
		'mapgyver.particle-camera-projection',
		(node) => node.node_type === 'mapgyver.particle.camera',
		{
			childFilter: (child) => {
				const mode = projectionMode(parent(child));
				if (['projection', 'background_color', 'lens', 'depth_of_field'].includes(child.decl_id))
					return true;
				if (mode !== 'Standard')
					return child.decl_id === 'projection_transform' || child.decl_id === mode.toLowerCase();
				return ['positioning', 'animation'].includes(child.decl_id);
			}
		}
	);
	registerNodeInspectorMatcher(
		'mapgyver.particle-camera-lens',
		(node) => node.decl_id === 'lens' && parent(node)?.node_type === 'mapgyver.particle.camera',
		{
			childFilter: (child) => {
				const field = child.decl_id.split('/').at(-1);
				const folder = parent(child);
				const sibling = (name: string) =>
					folder?.children
						.map((id) => appState.session?.getNodeData(id))
						.find((node) => node?.decl_id === `lens/${name}`);
				if (field === 'min_dist_fade') return sibling('min_distance')?.meta.enabled === true;
				if (field === 'max_dist_fade') return sibling('max_distance')?.meta.enabled === true;
				if (
					['lens_type', 'field_of_view', 'view_height'].includes(field ?? '') &&
					projectionMode(folder && parent(folder)) !== 'Standard'
				)
					return false;
				const lens = sibling('lens_type');
				const type = lens?.data.kind === 'parameter' ? lens.data.param.value : null;
				const orthographic = type?.kind === 'enum' && type.value === 'Orthographic';
				if (field === 'field_of_view') return !orthographic;
				if (field === 'view_height') return orthographic;
				return true;
			}
		}
	);
	const readParameter = (owner: UiNodeDto, declaration: string) => {
		const session = appState.session;
		if (!session) return null;
		const parameter = particleParameterChildren(session, owner).find(
			(node) => node.decl_id.split('/').at(-1) === declaration
		);
		return parameter?.data.kind === 'parameter' ? parameter.data.param.value : null;
	};
	registerNodeInspectorMatcher(
		'mapgyver.particle-camera-depth-of-field',
		(node) =>
			node.decl_id === 'depth_of_field' && parent(node)?.node_type === 'mapgyver.particle.camera',
		{
			childFilter: (child) => {
				if (child.decl_id !== 'depth_of_field/focus_element') return true;
				const folder = parent(child);
				const camera = folder && parent(folder);
				const anchor = camera && readParameter(camera, 'focus_anchor');
				return anchor?.kind === 'enum' && anchor.value === 'Element';
			}
		}
	);
	registerNodeInspectorMatcher(
		'mapgyver.particle-solid-mesh',
		(node) => node.node_type === particleSettingsType,
		{
			childFilter: (child) => {
				if (!['solid_mesh', 'material', 'volumetric_light'].includes(child.decl_id)) return true;
				const settings = parent(child);
				const mode = settings && readParameter(settings, 'render_mode');
				return mode?.kind === 'enum' && mode.value === 'Solid Mesh';
			}
		}
	);
	const isLocal = (owner: UiNodeDto) => {
		const toggle = readParameter(owner, 'local_force');
		return toggle?.kind === 'bool' && toggle.value;
	};
	const emitter = 'mapgyver.particle.emitter';
	const forceTypes = [
		fieldForceType,
		'mapgyver.particle.directional_force',
		'mapgyver.particle.vortex'
	];
	const particleOwners = [
		particleSettingsType,
		emitter,
		opticalEmitterType,
		opticalForceType,
		...forceTypes
	];
	registerNodeInspectorMatcher(
		'mapgyver.particle-parameter-folder',
		(node) => node.node_type === 'folder' && particleOwners.includes(parent(node)?.node_type ?? ''),
		{
			// The folder and its fields are real Golden nodes. Only filter irrelevant Inspector rows.
			childFilter: (child) => {
				const folder = parent(child);
				const owner = folder && parent(folder);
				if (!owner) return true;
				const field = child.decl_id.split('/').at(-1) ?? '';
				const value = (name: string) => readParameter(owner, name);
				const choice = (name: string) => {
					const parameter = value(name);
					return parameter?.kind === 'enum' ? parameter.value : null;
				};
				if (owner.node_type === particleSettingsType) {
					const solid = choice('render_mode') === 'Solid Mesh';
					if (field === 'sphere_lod') return choice('mesh_shape') === 'Faceted Sphere';
					if (field === 'cube_roundness')
						return choice('mesh_shape') === 'Cube' || choice('mesh_shape') === 'Faceted Cube';
					if (['shadow_limit', 'shadow_resolution', 'shadow_softness'].includes(field)) {
						const shadows = value('cast_shadows');
						return shadows?.kind === 'bool' && shadows.value;
					}
					if (['appearance', 'blend_mode', 'orient_particle', 'soft_edge'].includes(field))
						return !solid;
					return (
						field !== 'particle_stretch' ||
						(!solid && choice('orient_particle') === 'Along Velocity')
					);
				}
				if (owner.node_type === opticalEmitterType || owner.node_type === opticalForceType) {
					if (field === 'depth_texture' || field === 'depth_factor') return choice('mode') === '3D';
					if (field === 'falloff') return isLocal(owner);
					return true;
				}
				if (owner.node_type === emitter) {
					const shape = choice('shape');
					const mesh = shape === 'Mesh';
					const meshType = choice('mesh_type');
					if (field === 'plane_size' || field === 'media_mask') return shape === 'Plane';
					if (field === 'mask_source') {
						const mask = value('media_mask');
						return (
							shape === 'Plane' &&
							mask?.kind === 'reference' &&
							!!mask.uuid &&
							mask.uuid !== '00000000-0000-0000-0000-000000000000'
						);
					}
					if (field === 'mesh_file') return mesh && meshType === 'Custom';
					if (field === 'mesh_segments')
						return mesh && ['Torus', 'Cone', 'Egg', 'Teapot'].includes(meshType ?? '');
					if (field === 'mesh_height')
						return mesh && ['Pyramid', 'Cone', 'Egg', 'Teapot'].includes(meshType ?? '');
					if (field.startsWith('mesh_')) return mesh;
					if (field === 'torus_inner_radius' || field === 'torus_tube_radius')
						return shape === 'Torus' || (mesh && meshType === 'Torus');
					return true;
				}
				if (
					[
						'position',
						'radius',
						'weight_fade',
						'fade_curve',
						'inside_factor',
						'outside_factor'
					].includes(field)
				)
					return isLocal(owner);
				if (owner.node_type !== fieldForceType) return true;
				const kind = choice('field') ?? undefined;
				const noise = kind === 'Perlin' || kind === 'Curl';
				switch (field) {
					case 'rotation':
						return fieldHasAxis(kind);
					case 'strength':
						return kind !== 'Drag';
					case 'inward_pull':
						return kind === 'Vortex';
					case 'damping':
						return kind === 'Drag';
					case 'frequency':
					case 'evolution':
					case 'octaves':
						return noise;
					case 'roughness':
					case 'lacunarity': {
						const octaves = value('octaves');
						return noise && octaves?.kind === 'int' && octaves.value > 1;
					}
					default:
						return true;
				}
			}
		}
	);
	registerNodeInspectorMatcher(
		'mapgyver.particle-force-pattern-local',
		(node) => node.node_type === patternType || node.node_type === patternLayerType,
		{
			childFilter: (child) => {
				const pattern = parent(child);
				const group = pattern && parent(pattern);
				const session = appState.session;
				if (group?.node_type !== forceGroupType || !session || child.decl_id === 'count')
					return true;
				return children(session, group).some((node) => {
					if (node.node_type !== fieldForceType) return false;
					const field = readParameter(node, 'field');
					return isLocal(node) || (field?.kind === 'enum' && fieldHasAxis(field.value));
				});
			}
		}
	);
	registerNodeInspectorMatcher(
		'mapgyver.surface-inner-warp',
		(node) => node.node_type === 'folder' && node.decl_id === 'parameters/warp',
		{
			childFilter: (child) => {
				if (child.decl_id === 'parameters/warp/warp_mode') return true;
				const mode = parent(child)
					?.children.map((id) => appState.session?.getNodeData(id))
					.find((node) => node?.decl_id === 'parameters/warp/warp_mode');
				if (mode?.data.kind !== 'parameter' || mode.data.param.value.kind !== 'enum') return false;
				if (child.decl_id === 'parameters/warp/warp_points')
					return mode.data.param.value.value === 'CustomPoints';
				return mode.data.param.value.value === 'Grid';
			}
		}
	);
	registerNodeInspectorMatcher(
		'mapgyver.shader-textures',
		(node) => node.node_type === 'folder' && node.decl_id === 'parameters/shader_textures',
		{
			// The schema supplies true for a fresh folder. An omitted false on the wire
			// means it has been expanded, even at a depth where other folders fold.
			collapsedByDefault: false,
			childFilter: (child) => {
				const textures = parent(child);
				const parameters = textures && parent(textures);
				const channel = parameters && parent(parameters);
				const media = channel && channelOwner(appState.session, channel);
				return shaderTextureIsEditable(child, media);
			}
		}
	);
	registerNodeInspectorMatcher(
		'mapgyver.shader-uniforms',
		(node) =>
			node.node_type === 'folder' &&
			(node.decl_id === 'parameters/shader_uniforms' ||
				node.decl_id.startsWith('parameters/shader_uniforms/@')),
		{ collapsedByDefault: false }
	);
	registerNodeInspectorMatcher(
		'mapgyver.channel-parameters',
		(node) =>
			node.node_type === 'folder' &&
			node.decl_id === 'parameters' &&
			parent(node)?.node_type === 'mapgyver.media.channel',
		{ childFilter: visible, inlineChildren: true, childDensity: 'compact' }
	);
	registerNodeInspectorMatcher(
		'mapgyver.parameter-control-parameters',
		(node) =>
			node.node_type === 'folder' &&
			node.decl_id === 'parameters' &&
			parent(node)?.node_type === 'mapgyver.app_control.osc_action',
		{ childFilter: visible, inlineChildren: true }
	);
	registerNodeInspectorMatcher(
		'mapgyver.extension-media-settings',
		(node) => node.node_type === 'folder' && node.decl_id === 'extension_settings' && !!node.authored_type,
		{ inlineChildren: true }
	);
	registerNodeInspectorMatcher(
		'mapgyver.parameter-visibility',
		(node) =>
			node.node_type === 'folder' &&
			node.decl_id === 'parameters' &&
			!!parent(node)?.node_type.startsWith('mapgyver.'),
		{ childFilter: visible }
	);
}
