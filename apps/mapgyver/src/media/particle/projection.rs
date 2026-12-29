//! Output identities and physical projection geometry. The Final channel owns the simulation.
use super::{CameraNode, SceneNode};
use crate::{
    app::AppEngine,
    media::{
        ChannelNode, MediaNode,
        protocol::{ChannelDefinition, MediaKind, SizePolicy},
    },
};
use golden_core::{
    node::{Node, NodeId, NodeUserPermissions, ParameterValidationContext},
    parameter::ParamValue,
};
use golden_video::Extent2D;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::media) enum Projection {
    Standard,
    Room,
    Cylinder,
    Dome180,
    Dome210,
    Equirectangular,
}

impl Projection {
    pub fn read(camera: &CameraNode) -> Self {
        match camera.projection.get_ref().as_str() {
            "Room" => Self::Room,
            "Cylinder" => Self::Cylinder,
            "Dome" => match camera.dome_mode.get_ref().as_str() {
                "Dome Master 210°" => Self::Dome210,
                "Equirectangular" => Self::Equirectangular,
                _ => Self::Dome180,
            },
            _ => Self::Standard,
        }
    }

    pub fn room_for_validation(camera: &CameraNode, change: &ParameterValidationContext<'_>) -> bool {
        match change.proposed_value(camera.projection.id()) {
            Some(ParamValue::Enum(mode)) => mode.as_str() == "Room",
            _ => Self::read(camera) == Self::Room,
        }
    }

    pub fn shape(self, definition: &mut ChannelDefinition) {
        let aspect = match self {
            Self::Dome180 | Self::Dome210 => 1,
            Self::Equirectangular => 2,
            _ => return,
        };
        let canvas = match definition.size {
            SizePolicy::Fixed { extent } => extent,
            SizePolicy::Automatic => super::super::resolution::default_canvas(),
        };
        let height = canvas.height().min((canvas.width() / aspect).max(1));
        definition.size = SizePolicy::Fixed {
            extent: Extent2D::new(aspect * height, height).expect("positive dome extent"),
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::media) enum Face {
    Front,
    Right,
    Back,
    Left,
    Floor,
    Ceiling,
}

impl Face {
    const ALL: [Self; 6] = [
        Self::Front,
        Self::Right,
        Self::Back,
        Self::Left,
        Self::Floor,
        Self::Ceiling,
    ];

    fn id(self, camera: &CameraNode) -> Option<NodeId> {
        match self {
            Self::Front => camera.front.current_id(),
            Self::Right => camera.right.current_id(),
            Self::Back => camera.back.current_id(),
            Self::Left => camera.left.current_id(),
            Self::Floor => camera.floor.current_id(),
            Self::Ceiling => camera.ceiling.current_id(),
        }
    }

    pub fn find(camera: &CameraNode, id: NodeId) -> Option<Self> {
        Self::ALL.into_iter().find(|face| face.id(camera) == Some(id))
    }

    pub fn enabled(self, camera: &CameraNode) -> bool {
        match self {
            Self::Front => camera.front_enabled.get(),
            Self::Right => camera.right_enabled.get(),
            Self::Back => camera.back_enabled.get(),
            Self::Left => camera.left_enabled.get(),
            Self::Floor => camera.floor_enabled.get(),
            Self::Ceiling => camera.ceiling_enabled.get(),
        }
    }
}

pub(in crate::media) fn face_channel(label: &str) -> ChannelNode {
    let mut node = ChannelNode::from_definition(label.into(), ChannelDefinition::for_media(MediaKind::ParticleSystem));
    node.node_data_mut().meta.user_permissions = NodeUserPermissions::none();
    node
}

pub(in crate::media) fn camera<'a>(engine: &'a AppEngine, media: &MediaNode) -> Option<&'a CameraNode> {
    camera_from(media, |id| engine.nodes.get(id).map(|node| node as &dyn Node))
}

pub(in crate::media) fn camera_from<'a>(
    media: &MediaNode,
    lookup: impl Fn(NodeId) -> Option<&'a dyn Node>,
) -> Option<&'a CameraNode> {
    let scene = lookup(media.particle_scene_node()?)?
        .as_any()
        .downcast_ref::<SceneNode>()?;
    lookup(scene.camera.current_id()?)?
        .as_any()
        .downcast_ref::<CameraNode>()
}

pub(in crate::media) fn owner<'a>(node: &dyn Node, lookup: impl Fn(NodeId) -> Option<&'a dyn Node>) -> Option<NodeId> {
    let room = lookup(node.node_data().parent?)?;
    let camera = lookup(room.node_data().parent?)?
        .as_any()
        .downcast_ref::<CameraNode>()?;
    Face::find(camera, node.id())?;
    let scene = lookup(camera.node_data().parent?)?
        .as_any()
        .downcast_ref::<SceneNode>()?;
    let media = lookup(scene.node_data().parent?)?
        .as_any()
        .downcast_ref::<MediaNode>()?;
    (scene.camera.current_id() == Some(camera.id())
        && media.kind() == MediaKind::ParticleSystem
        && media.particle_scene_node() == Some(scene.id()))
    .then_some(media.id())
}

pub(in crate::media) fn outputs(camera: &CameraNode) -> [Option<NodeId>; 6] {
    Face::ALL.map(|face| face.id(camera))
}

#[cfg(particle_gpu)]
pub(in crate::media) fn main_channel(
    engine: &AppEngine,
    media: &MediaNode,
) -> Option<crate::media::protocol::ChannelReference> {
    use crate::app::AppNode;
    use crate::media::protocol::{ChannelId, ChannelReference, MediaId};
    let node = engine.nodes.get(media.channels_node()?)?;
    let mut next = node.node_data().first_child;
    while let Some(id) = next {
        let node = engine.nodes.get(id)?;
        if matches!(node, AppNode::MediaChannel(_)) {
            return Some(ChannelReference {
                media: MediaId(media.node_data().meta.uuid),
                channel: ChannelId(node.node_data().meta.uuid),
            });
        }
        next = node.node_data().next_sibling;
    }
    None
}

#[cfg(particle_gpu)]
mod raster {
    use super::*;
    use golden_core::parameter::Vec3;
    use golden_video::plan::RasterParameters;

    type Point = [f64; 3];

    const fn xyz(Vec3 { x, y, z }: Vec3) -> Point {
        [x, y, z]
    }

    fn reg([x, y, z]: Point, w: f64) -> [f32; 4] {
        [x as f32, y as f32, z as f32, w as f32]
    }

    // Keep shader math finite without restricting the authored numbers or their controls.
    fn position(value: Vec3) -> Point {
        xyz(value).map(|p| p.clamp(-1.0e15, 1.0e15))
    }

    fn dimension(value: f64) -> f64 {
        value.abs().clamp(0.0001, 1.0e15)
    }

    fn dot(a: Point, b: Point) -> f64 {
        (0..3).map(|i| a[i] * b[i]).sum()
    }

    fn cross([x, y, z]: Point, [a, b, c]: Point) -> Point {
        [y * c - z * b, z * a - x * c, x * b - y * a]
    }

    #[derive(Clone, Copy)]
    struct Rotation(Point, f64);

    impl Rotation {
        fn times(self, rhs: Self) -> Self {
            let Self(a, w) = self;
            let Self(b, t) = rhs;
            let c = cross(a, b);
            Self(std::array::from_fn(|i| w * b[i] + t * a[i] + c[i]), w * t - dot(a, b))
        }

        fn around(axis: usize, degrees: f64) -> Self {
            let (s, c) = (0.5 * degrees.rem_euclid(360.0).to_radians()).sin_cos();
            let mut v = [0.0; 3];
            v[axis] = s;
            Self(v, c)
        }

        fn read(camera: &CameraNode) -> Self {
            let [x, y, z] = xyz(camera.projection_rotation.get());
            // Same reflected authored Euler convention as the editor and emitter basis.
            Self::around(2, z).times(Self::around(1, -y)).times(Self::around(0, -x))
        }

        fn apply(self, p: Point) -> Point {
            let t = cross(self.0, p).map(|v| 2.0 * v);
            let u = cross(self.0, t);
            std::array::from_fn(|i| p[i] + self.1 * t[i] + u[i])
        }

        fn register(self, extra: f64) -> [f32; 4] {
            reg(self.0.map(|v| if self.1 < 0.0 { -v } else { v }), extra)
        }
    }

    fn world_eye(camera: &CameraNode, rotation: Rotation, local: Point) -> Point {
        let origin = position(camera.projection_position.get());
        let eye = rotation.apply(local);
        std::array::from_fn(|i| origin[i] + eye[i])
    }

    pub(in crate::media) fn distance_limits(engine: &AppEngine, camera: &CameraNode) -> [f32; 4] {
        let enabled = |id| {
            engine
                .nodes
                .get(id)
                .is_some_and(|node| node.node_data().effective_enabled)
        };
        let finite = |value: f64| value.clamp(0.0, f64::from(f32::MAX)) as f32;
        let mut limits = [0.0, 0.0, -1.0, 0.0];
        if enabled(camera.min_distance.id()) {
            limits[0] = finite(camera.min_distance.get());
            limits[1] = finite(camera.min_dist_fade.get());
        }
        if enabled(camera.max_distance.id()) {
            limits[2] = finite(camera.max_distance.get());
            limits[3] = finite(camera.max_dist_fade.get());
        }
        limits
    }

    pub(in crate::media) fn room(engine: &AppEngine, camera: &CameraNode, face: Face) -> RasterParameters {
        let [w, h, d] = xyz(camera.room_size.get()).map(dimension);
        let anchor = match camera.room_anchor.get_ref().as_str() {
            "Front" => [0.0, 0.0, d * 0.5],
            "Right" => [w * 0.5, 0.0, 0.0],
            "Back" => [0.0, 0.0, -d * 0.5],
            "Left" => [-w * 0.5, 0.0, 0.0],
            _ => [0.0; 3],
        };
        let offset = position(camera.room_offset.get());
        let eye = std::array::from_fn(|i| anchor[i] + offset[i]);
        let rotation = Rotation::read(camera);
        let y = h * 0.5;
        // The views touch at the physical edges, even when the eye is not at room center.
        let (center, axis, degrees, width, height) = match face {
            Face::Front => ([0., y, d * 0.5], 1, 0., w, h),
            Face::Right => ([w * 0.5, y, 0.], 1, 90., d, h),
            Face::Back => ([0., y, -d * 0.5], 1, 180., w, h),
            Face::Left => ([-w * 0.5, y, 0.], 1, -90., d, h),
            Face::Floor => ([0., 0., 0.], 0, 90., w, d),
            Face::Ceiling => ([0., h, 0.], 0, -90., w, d),
        };
        let face = Rotation::around(axis, degrees);
        let delta = std::array::from_fn(|i| eye[i] - center[i]);
        let dx = dot(delta, face.apply([1., 0., 0.]));
        let dy = dot(delta, face.apply([0., 1., 0.]));
        let depth = -dot(delta, face.apply([0., 0., 1.]));
        RasterParameters::new(&[
            reg(world_eye(camera, rotation, eye), -1.0),
            reg([2.0 / width, 2.0 / height, 2.0 * dx / width], 2.0 * dy / height),
            rotation.times(face).register(depth),
            distance_limits(engine, camera),
        ])
        .expect("bounded room camera")
    }

    #[derive(Clone, Copy, Debug)]
    pub(in crate::media) struct Immersive {
        pub view: [[f32; 4]; 4],
        pub cylinder_eye: [f32; 3],
    }

    pub(in crate::media) fn immersive(camera: &CameraNode, projection: Projection, limits: [f32; 4]) -> Immersive {
        let rotation = Rotation::read(camera);
        let mut cylinder_eye = [0.0; 3];
        match projection {
            Projection::Cylinder => {
                let [x, y, z] = position(camera.cylinder_eye.get());
                cylinder_eye = [x, y, z].map(|v| v as f32);
                let half_angle = camera.cylinder_spread.get().to_radians() * 0.5;
                let ground = camera.cylinder_ground.get().clamp(-1.0e15, 1.0e15);
                Immersive {
                    cylinder_eye,
                    view: [
                        reg(world_eye(camera, rotation, [x, y + ground, z]), -2.0),
                        reg(
                            [
                                dimension(camera.cylinder_radius.get()),
                                dimension(camera.cylinder_height.get()),
                                camera.cylinder_angle.get().rem_euclid(360.0).to_radians(),
                            ],
                            half_angle,
                        ),
                        rotation.register(0.0),
                        limits,
                    ],
                }
            }
            Projection::Dome180 | Projection::Dome210 | Projection::Equirectangular => Immersive {
                cylinder_eye,
                view: [
                    reg(
                        world_eye(camera, rotation, [0.0; 3]),
                        match projection {
                            Projection::Dome180 => -3.0,
                            Projection::Dome210 => -4.0,
                            _ => -5.0,
                        },
                    ),
                    reg(
                        [
                            dimension(camera.dome_radius.get()) / dimension(camera.dome_height.get()),
                            0.0,
                            0.0,
                        ],
                        0.0,
                    ),
                    rotation.register(0.0),
                    limits,
                ],
            },
            _ => Immersive {
                cylinder_eye,
                view: [reg([0.0; 3], -6.0), [0.0; 4], [0.0; 4], limits],
            },
        }
    }
}
#[cfg(particle_gpu)]
pub(in crate::media) use raster::{Immersive, distance_limits, immersive, room};
