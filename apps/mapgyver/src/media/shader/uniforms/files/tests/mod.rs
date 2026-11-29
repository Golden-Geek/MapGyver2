use super::*;
use crate::media::protocol::{ChannelId, MediaId};
use golden_core::node::NodeUuid;

#[test]
fn file_inputs_are_available_without_a_renderer_and_refresh_after_changes() {
    let catalog = Catalog::default();
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    let reference = ChannelReference {
        media: MediaId(NodeUuid(Uuid::new_v4())),
        channel: ChannelId(NodeUuid(Uuid::new_v4())),
    };
    let file = crate::media::parse_file("effect.fs").unwrap().unwrap();
    let source = |default| {
        format!(
            r#"/*{{"INPUTS":[{{"NAME":"gain","LABEL":"Gain","TYPE":"float","DEFAULT":{default}}}]}}*/
            void main() {{ gl_FragColor = vec4(gain); }}"#
        )
    };
    let wait_for_layout = |previous| {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some((revision, uniforms)) = catalog.get(root, reference, FragmentFormat::Isf, &file).unwrap()
                && Some(revision) != previous
            {
                return (revision, uniforms);
            }
            assert!(Instant::now() < deadline, "shader input layout did not refresh");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    std::fs::write(root.join("effect.fs"), source(0.25)).unwrap();
    let (first, inputs) = wait_for_layout(None);
    assert_eq!(inputs[0].label.as_deref(), Some("Gain"));
    assert_eq!(inputs[0].default, golden_video::shader::UniformValue::Float(0.25));
    assert_eq!(catalog.revision(reference), Some(first));

    std::fs::write(root.join("effect.fs"), source(0.75)).unwrap();
    let (second, inputs) = wait_for_layout(Some(first));
    assert_eq!(inputs[0].default, golden_video::shader::UniformValue::Float(0.75));
    assert_eq!(catalog.revision(reference), Some(second));

    let other = crate::media::parse_file("other.fs").unwrap().unwrap();
    assert!(
        catalog
            .get(root, reference, FragmentFormat::Isf, &other)
            .unwrap()
            .is_none()
    );
    assert_eq!(catalog.revision(reference), None);
}
