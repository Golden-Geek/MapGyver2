use super::*;
use crate::preferences::{AUTOMATIC, catalog::choices};
use golden_video::native::{AdapterId, AdapterOutputs};

#[test]
fn missing_physical_identity_does_not_hide_other_gpus_or_persist_a_luid() {
    let identified = AdapterInfo {
        id: AdapterId { low: 2, high: 0 },
        physical_id: Ok(PhysicalAdapterId::from_key("pnp:PCI\\MODEL\\IDENTIFIED").unwrap()),
        description: "Identified GPU".into(),
        software: false,
        vendor_id: 0,
        device_id: 0,
        dedicated_video_memory: 0,
        shared_system_memory: 0,
        outputs: AdapterOutputs::Observed(Vec::new()),
    };
    let mut unknown = identified.clone();
    unknown.id.low = 1;
    unknown.description = "Unknown GPU".into();
    unknown.physical_id = Err(0x8007_0490_u32 as i32);
    let mut software = unknown.clone();
    software.software = true;
    software.id.low = 3;
    let (available, warnings) = observed_choices(&[unknown.clone(), software, identified.clone()]);

    let identified_key = identified.physical_id.unwrap().key();
    let options = choices(&available, AUTOMATIC, &Default::default()).unwrap();
    assert_eq!(available, [(identified_key.clone(), identified.description)]);
    assert_eq!(options.as_slice().len(), 2);
    assert!(options.contains_variant(AUTOMATIC));
    assert!(options.contains_variant(&identified_key));
    assert!(!options.contains_variant(&unknown.id.key()));
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains(&unknown.id.key()));
    assert!(warnings[0].contains("0x80070490"));
}
