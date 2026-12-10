use super::*;
use crate::media::protocol::{ChannelId, MediaId};
use golden_core::node::NodeUuid;
use uuid::Uuid;

#[test]
fn desktop_camera_control_is_scoped_to_the_view_and_project() {
    let views = Views::default();
    let reference = ChannelReference {
        media: MediaId(NodeUuid(Uuid::new_v4())),
        channel: ChannelId(NodeUuid(Uuid::new_v4())),
    };
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let camera = |view, generation, parameters| {
        serde_json::to_string(&PortableParticleRequest::Camera {
            project_generation: generation,
            reference,
            view,
            parameters,
        })
        .unwrap()
    };
    let status = |view, generation| {
        serde_json::to_string(&PortableParticleRequest::Status {
            project_generation: generation,
            reference,
            view,
        })
        .unwrap()
    };

    let installed = views.camera(1, reference, first).unwrap();
    let home_camera = views.camera(1, reference, second).unwrap();
    let mut moved = home();
    moved[0][0] += 12.0;
    assert_eq!(views.control(1, &camera(first, 1, moved)).unwrap(), "null");
    // Both installations use the public shared raster block. Their debug snapshots show that
    // control changed the existing slot, without replacing the other viewport's slot.
    assert_ne!(format!("{installed:?}"), format!("{home_camera:?}"));
    let mut invalid = moved;
    invalid[0][3] = 0.0;
    assert!(views.control(1, &camera(first, 1, invalid)).is_err());
    let mut ortho = invalid;
    ortho[1][3] = -2.0;
    ortho[2][3] = -410.0;
    ortho[3][3] = 730.0;
    assert_eq!(views.control(1, &camera(first, 1, ortho)).unwrap(), "null");
    let mut invalid_viewport = ortho;
    invalid_viewport[3][3] = 0.0;
    assert!(views.control(1, &camera(first, 1, invalid_viewport)).is_err());
    views.report(1, reference, first, Some("GLSL error".into()));
    assert_eq!(views.control(1, &status(first, 1)).unwrap(), "\"GLSL error\"");
    assert_eq!(views.control(1, &status(second, 1)).unwrap(), "null");
    let reloaded = views.camera(2, reference, first).unwrap();
    assert_eq!(format!("{reloaded:?}"), format!("{home_camera:?}"));
    assert_eq!(views.control(2, &status(first, 1)).unwrap(), "null");
    assert_eq!(views.control(2, &status(first, 2)).unwrap(), "null");
    assert!(views.camera(1, reference, first).is_none());
}
