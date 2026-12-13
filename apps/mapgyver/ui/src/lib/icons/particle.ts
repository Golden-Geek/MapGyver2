import type { UiNodeDto } from 'golden_ui';
import {
	fieldForceType,
	lightGroupType,
	opticalEmitterType,
	opticalForceType,
	particleLightType,
	patternLayerType
} from '../particle/scene';
import scene from './nodes/particle.svg';
import emitter from './nodes/particle-emitter.svg';
import emitterGroup from './nodes/particle-emitter-group.svg';
import force from './nodes/particle-force.svg';
import directional from './nodes/particle-directional.svg';
import vortex from './nodes/particle-vortex.svg';
import radial from './nodes/particle-radial.svg';
import orthoaxial from './nodes/particle-orthoaxial.svg';
import noise from './nodes/particle-noise.svg';
import curl from './nodes/particle-curl.svg';
import drag from './nodes/particle-drag.svg';
import forceGroup from './nodes/particle-force-group.svg';
import pattern from './nodes/particle-pattern.svg';
import camera from './nodes/particle-camera.svg';
import light from './nodes/particle-light.svg';
import lightGroup from './nodes/particle-light-group.svg';
import behavior from './nodes/particle-behavior.svg';
import opticalEmitter from './nodes/particle-optical-emitter.svg';
import opticalForce from './nodes/particle-optical-force.svg';

const forces = new Map([
	['Directional', directional],
	['Vortex', vortex],
	['Orthoradial', vortex],
	['Radial', radial],
	['Orthoaxial', orthoaxial],
	['Perlin', noise],
	['Curl', curl],
	['Drag', drag]
]);

export const forceIcon = (kind: string) => forces.get(kind) ?? force;

export function resolveParticleIcon(
	node: UiNodeDto,
	lookup: (id: number) => UiNodeDto | null | undefined
) {
	if (node.node_type !== fieldForceType) return null;
	const field = node.children.map(lookup).find((child) => child?.decl_id === 'field');
	const value = field?.data.kind === 'parameter' ? field.data.param.value : null;
	return value?.kind === 'enum' ? forceIcon(value.value) : force;
}

export const particleNodeIcons = {
	'mapgyver.particle.scene': scene,
	'mapgyver.particle.emitter': emitter,
	[opticalEmitterType]: opticalEmitter,
	[opticalForceType]: opticalForce,
	'mapgyver.particle.emitter_group': emitterGroup,
	'mapgyver.particle.directional_force': directional,
	'mapgyver.particle.vortex': vortex,
	[fieldForceType]: force,
	'mapgyver.particle.force_group': forceGroup,
	'mapgyver.particle.group_pattern': pattern,
	[patternLayerType]: pattern,
	'mapgyver.particle.camera': camera,
	[particleLightType]: light,
	[lightGroupType]: lightGroup,
	'mapgyver.particle.behavior_definition': behavior,
	'mapgyver.particle.behavior_instance': behavior
};
