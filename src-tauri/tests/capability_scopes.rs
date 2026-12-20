//! What the app's capability files let the frontend read from disk.

use serde_json::Value;

fn default_capability() -> Value {
    serde_json::from_str(include_str!("../capabilities/default.json")).unwrap()
}

fn permission<'a>(capability: &'a Value, identifier: &str) -> Option<&'a Value> {
    capability["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p.as_str() == Some(identifier) || p["identifier"].as_str() == Some(identifier))
}

/// A calendar file is read only after the person picks it, so the text read
/// carries no paths of its own: the picked file is the whole scope.
#[test]
fn calendar_files_are_read_only_when_picked() {
    let capability = default_capability();
    assert_eq!(
        capability.get("platforms"),
        None,
        "applies on every platform"
    );
    let read_text = permission(&capability, "fs:allow-read-text-file")
        .expect("reading a picked calendar file needs the read-text-file command");
    assert_eq!(read_text["allow"], serde_json::json!([]));
    assert!(permission(&capability, "dialog:default").is_some());
    for broad in ["fs:default", "fs:read-all", "fs:allow-read", "fs:scope"] {
        assert!(
            permission(&capability, broad).is_none(),
            "{broad} is never granted"
        );
    }
}
