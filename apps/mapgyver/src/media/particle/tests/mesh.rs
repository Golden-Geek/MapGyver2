use super::*;
use base64::Engine;

const OBJ: &str = "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n";
const FBX: &str = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
    FBXVersion: 7400
}
Objects:  {
    Geometry: 1, "Geometry::Tetrahedron", "Mesh" {
        Vertices: *12 { a: 0,0,0, 1,0,0, 0,1,0, 0,0,1 }
        PolygonVertexIndex: *12 { a: 0,2,-2, 0,1,-4, 0,3,-3, 1,2,-4 }
    }
    Model: 2, "Model::Tetrahedron", "Mesh" {
    }
}
Connections:  {
    C: "OO",1,2
    C: "OO",2,0
}
"#;

fn request(source: Source, mode: Mode) -> Request {
    Request {
        source,
        mode,
        segments: 16,
        height: 1.0f32.to_bits(),
    }
}

#[test]
fn all_procedural_shapes_prepare_all_emission_modes() {
    for source in [
        Source::Torus {
            inner: 0.75f64.to_bits(),
            tube: 0.25f64.to_bits(),
        },
        Source::Pyramid,
        Source::Cone,
        Source::Egg,
        Source::Teapot,
    ] {
        for mode in [Mode::Vertices, Mode::Edges, Mode::Surface, Mode::Volume] {
            let prepared =
                prepare(&request(source.clone(), mode)).unwrap_or_else(|error| panic!("{source:?}, {mode:?}: {error}"));
            assert!(prepared.entries > 0);
            assert!(
                prepared
                    .half_extent
                    .into_iter()
                    .all(|extent| extent > 0.0 && extent.is_finite())
            );
        }
    }
}

#[test]
fn imports_obj_stl_fbx_glb_and_gltf_with_external_and_embedded_buffers() {
    let directory = tempfile::tempdir().unwrap();
    let stl = r"solid triangle
facet normal 0 0 1
outer loop
vertex 0 0 0
vertex 1 0 0
vertex 0 1 0
endloop
endfacet
endsolid triangle
";
    let mut buffer = Vec::new();
    for position in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        buffer.extend(position.to_le_bytes());
    }
    let gltf = |uri: Option<String>| {
        let mut document = serde_json::json!({
            "asset": { "version": "2.0" },
            "scene": 0, "scenes": [{ "nodes": [0] }],
            "nodes": [{ "mesh": 0 }, { "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": {"POSITION": 0} }] }],
            "accessors": [{ "bufferView": 0, "componentType": 5126, "count": 3,
                "type": "VEC3", "min": [0,0,0], "max": [1,1,0] }],
            "bufferViews": [{ "buffer": 0, "byteLength": 36 }],
            "buffers": [{ "byteLength": 36 }]
        });
        if let Some(uri) = uri {
            document["buffers"][0]["uri"] = serde_json::Value::String(uri);
        }
        document.to_string().into_bytes()
    };
    let mut glb = b"glTF".to_vec();
    let mut json = gltf(None);
    json.resize(json.len().next_multiple_of(4), b' ');
    glb.extend(2u32.to_le_bytes());
    glb.extend(((28 + json.len() + buffer.len()) as u32).to_le_bytes());
    glb.extend((json.len() as u32).to_le_bytes());
    glb.extend(b"JSON");
    glb.extend(json);
    glb.extend((buffer.len() as u32).to_le_bytes());
    glb.extend(b"BIN\0");
    glb.extend(&buffer);
    std::fs::write(directory.path().join("triangle.bin"), &buffer).unwrap();
    let embedded = format!(
        "data:application/octet-stream;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(buffer)
    );
    for (name, bytes, expected) in [
        ("mesh.obj", OBJ.as_bytes().to_vec(), 4),
        ("mesh.fbx", FBX.as_bytes().to_vec(), 4),
        ("mesh.stl", stl.as_bytes().to_vec(), 1),
        ("mesh.glb", glb, 1),
        ("external.gltf", gltf(Some("triangle.bin".into())), 1),
        ("embedded.gltf", gltf(Some(embedded)), 1),
    ] {
        let file = directory.path().join(name);
        std::fs::write(&file, bytes).unwrap();
        let source = Source::Custom(file);
        let prepared =
            prepare(&request(source.clone(), Mode::Surface)).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(prepared.entries, expected, "{name}");
        let volume = prepare(&request(source, Mode::Volume));
        if expected == 4 {
            assert!(volume.unwrap().entries > 1000, "{name}");
        } else {
            assert!(volume.unwrap_err().contains("watertight"), "{name}");
        }
    }
}

#[test]
fn weighted_sampling_preserves_relative_measure() {
    let table = alias_table(&[1.0, 3.0, 8.0]);
    let mut distribution = [0.0; 3];
    for (slot, (alias, probability)) in table.into_iter().enumerate() {
        distribution[slot] += probability / 3.0;
        distribution[alias] += (1.0 - probability) / 3.0;
    }
    for (actual, expected) in distribution.into_iter().zip([1.0, 3.0, 8.0]) {
        assert!((actual - expected / 12.0).abs() < 1e-12);
    }
}
