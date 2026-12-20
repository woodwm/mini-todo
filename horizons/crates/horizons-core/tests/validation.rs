use horizons_core::mutation::{Operation, Patch};
use serde_json::{from_value, json, to_value};

#[test]
fn nullable_fields_require_explicit_clearing_and_patch_roundtrip_preserves_intent() {
    let target = json!({"id":"1","expected_revision":"1"});
    for (op, field) in [
        ("set_parent", "parent"),
        ("set_deadline", "deadline"),
        ("assign_task", "project"),
    ] {
        let mut request = json!({"op":op,"target":target});
        assert!(from_value::<Operation>(request.clone()).is_err());
        request[field] = json!(null);
        assert_eq!(
            to_value(from_value::<Operation>(request.clone()).unwrap()).unwrap(),
            request
        );
    }

    let patch =
        from_value::<Operation>(json!({"op":"update_task","target":target,"notes":null})).unwrap();
    assert!(matches!(
        patch,
        Operation::UpdateTask {
            title: Patch::Unchanged,
            notes: Patch::Clear,
            ..
        }
    ));
    let wire = to_value(patch).unwrap();
    assert!(wire.get("title").is_none());
    assert_eq!(wire.get("notes"), Some(&json!(null)));
}
