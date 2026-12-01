use serde_json::json;

use super::{ask, home, named, question, recorded, switches};

#[test]
fn other_agents_get_no_claude_meta_enter_plan_mode_and_are_still_refused() {
    for agent in ["opencode", "gemini"] {
        let home = home();
        let record = home.cwd.join("wire.jsonl");
        let args = [
            "--modes",
            "--ask-permission",
            "--record",
            record.to_str().unwrap(),
        ];
        let (finished, _) = ask(&home, &named(agent, &args), None);

        let new = recorded(&record, "session/new");
        assert!(
            new["params"]["_meta"].get("claudeCode").is_none(),
            "{agent}: {new}"
        );
        assert_eq!(switches(&record), [json!(["mode", "plan"])], "{agent}");
        let wire = std::fs::read_to_string(&record).unwrap();
        assert!(
            wire.find("session/set_config_option") < wire.find("session/prompt"),
            "the mode is set before the prompt"
        );
        assert!(
            finished.session.reply.contains(r#""optionId":"reject""#),
            "{}",
            finished.session.reply
        );
        let init = recorded(&record, "initialize");
        assert_eq!(
            init["params"]["clientCapabilities"]["fs"]["writeTextFile"],
            false
        );
        assert_ne!(init["params"]["clientCapabilities"]["terminal"], true);
    }
}

#[test]
fn claude_keeps_its_mode_and_its_adapter_gets_the_meta_under_any_id() {
    let home = home();
    let record = home.cwd.join("wire.jsonl");
    let args = ["--modes", "--record", record.to_str().unwrap()];
    ask(&home, &named("claude", &args), None);
    assert!(switches(&record).is_empty());

    let record = home.cwd.join("renamed.jsonl");
    let mut launch = named("mine", &["--record", record.to_str().unwrap()]);
    let link = home.cwd.join("claude-agent-acp");
    std::os::unix::fs::symlink(&launch.command, &link).unwrap();
    launch.command = link;
    ask(&home, &launch, None);
    let new = recorded(&record, "session/new");
    assert_eq!(new["params"]["_meta"], json!(sigil_acp::read_only_meta()));
}

#[test]
fn an_agent_that_will_not_enter_its_read_only_mode_gets_no_prompt() {
    let home = home();
    let record = home.cwd.join("wire.jsonl");
    let args = [
        "--modes",
        "--refuse-mode",
        "--record",
        record.to_str().unwrap(),
    ];
    let error = sigil_acp::ask(
        &home.paths,
        &named("opencode", &args),
        question(&home),
        |_| {},
        std::future::pending(),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("read-only \"plan\" mode"), "{error}");
    assert!(
        !std::fs::read_to_string(&record)
            .unwrap()
            .contains("session/prompt")
    );
}

#[test]
fn a_large_catalog_is_read_from_session_new_alone() {
    let home = home();
    let record = home.cwd.join("wire.jsonl");
    let args = [
        "--options",
        "--models",
        "60",
        "--record",
        record.to_str().unwrap(),
    ];
    let launch = named("opencode", &args);
    let options =
        sigil_acp::discover(&home.paths, &launch, &home.cwd, std::future::pending()).unwrap();
    assert_eq!(options.models.len(), 60);
    let shared: Vec<&str> = options
        .efforts_for(Some("m42"))
        .iter()
        .map(|e| e.value.as_str())
        .collect();
    assert_eq!(shared, ["default", "low", "high"]);
    assert!(switches(&record).is_empty(), "no switch per model");
    assert!(
        recorded(&record, "session/new")["params"]["_meta"]
            .get("claudeCode")
            .is_none()
    );
}

#[test]
fn legacy_modes_switch_via_session_set_mode_and_refuse_prompt_on_rejection() {
    let home = home();
    let record = home.cwd.join("legacy.jsonl");
    let args = ["--legacy-modes", "--record", record.to_str().unwrap()];
    ask(&home, &named("gemini", &args), None);
    let wire = std::fs::read_to_string(&record).unwrap();
    let set_pos = wire
        .find("\"session/set_mode\"")
        .expect("session/set_mode sent");
    let prompt_pos = wire
        .find("\"session/prompt\"")
        .expect("session/prompt sent");
    assert!(set_pos < prompt_pos);
    let set_req = recorded(&record, "session/set_mode");
    assert_eq!(set_req["params"]["modeId"], "plan");

    let refused = home.cwd.join("legacy-refused.jsonl");
    let args = [
        "--legacy-modes",
        "--refuse-mode",
        "--record",
        refused.to_str().unwrap(),
    ];
    let error = sigil_acp::ask(
        &home.paths,
        &named("gemini", &args),
        question(&home),
        |_| {},
        std::future::pending(),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("read-only \"plan\" mode"), "{error}");
    assert!(
        !std::fs::read_to_string(&refused)
            .unwrap()
            .contains("session/prompt")
    );
}
