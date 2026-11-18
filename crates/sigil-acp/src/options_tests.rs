use serde_json::json;

use super::*;

fn level(value: &str, name: &str) -> Level {
    Level {
        value: value.into(),
        name: name.into(),
    }
}

#[test]
fn selects_are_found_by_category_then_by_id_and_groups_flatten() {
    let options = json!([
        {"id": "mode", "category": "mode", "type": "select", "options": []},
        {"id": "m", "category": "model", "type": "select", "options": [
            {"value": "sonnet", "name": "Sonnet 5.5", "description": "balanced"},
            {"group": "older", "name": "Older", "options": [{"value": "claude-opus-4-8", "name": "Opus 4.8"}]}
        ]},
        {"id": "effort", "type": "select", "options": [{"value": "high", "name": "High"}]}
    ]);
    let (model, effort) = selects(&options);
    let model = model.unwrap();
    assert_eq!(model.id, "m");
    assert_eq!(
        model.levels,
        [
            (level("sonnet", "Sonnet 5.5"), Some("balanced".into())),
            (level("claude-opus-4-8", "Opus 4.8"), None)
        ]
    );
    assert_eq!(
        effort.unwrap().id,
        "effort",
        "no category, so the Claude adapter's id"
    );
    assert_eq!(selects(&json!(null)), (None, None));
    let boolean = json!([{"id": "model", "type": "boolean", "currentValue": true}]);
    assert_eq!(selects(&boolean), (None, None), "only a select is a choice");
}

#[test]
fn efforts_follow_the_model_and_fall_back_to_the_first() {
    let options = AgentOptions {
        models: vec![
            ModelOption {
                value: "default".into(),
                name: "Default".into(),
                description: None,
                efforts: vec![level("low", "Low")],
            },
            ModelOption {
                value: "fast".into(),
                name: "Fast".into(),
                description: None,
                efforts: Vec::new(),
            },
        ],
        ..AgentOptions::default()
    };
    assert!(options.efforts_for(Some("fast")).is_empty());
    assert_eq!(options.efforts_for(None), [level("low", "Low")]);
    assert_eq!(options.efforts_for(Some("gone")), [level("low", "Low")]);
    let flat = AgentOptions {
        efforts: vec![level("high", "High")],
        ..AgentOptions::default()
    };
    assert_eq!(flat.efforts_for(None), [level("high", "High")]);
}
