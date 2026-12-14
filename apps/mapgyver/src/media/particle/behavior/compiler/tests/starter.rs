use super::*;
use crate::media::particle::behavior::STARTER_SOURCE;

#[test]
fn particle_starter_links_both_hooks_without_declared_inputs() {
    let definitions = [Hook::Force, Hook::Spawn].map(|hook| Definition {
        id: NodeUuid(uuid::Uuid::new_v4()),
        hook,
        legacy_z: false,
        source: STARTER_SOURCE.into(),
        fields: Arc::from([]),
    });
    link(Arc::from(definitions)).unwrap_or_else(|error| panic!("{error}"));
}
