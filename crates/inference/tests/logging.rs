//! What the supervisor leaves in the log (ADR 0021): model loads with path, size, checksum and load time,
//! generation timings, and no AI text unless verbose AI logging is on.
mod support;

use diagnostics::{install_global, LogConfig, Logger};
use inference::{Cancel, GenerateRequest, Message};
use serde_json::Value;
use support::{rtx, tiers, Rig};

fn lines(logger: &Logger) -> Vec<Value> {
    std::fs::read_to_string(logger.current_path())
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

// One test: the log is process-wide.
#[test]
fn loads_and_generations_are_logged_without_ai_text_unless_verbose() {
    let logs = tempfile::tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(logs.path())).unwrap();
    install_global(logger.clone());

    let rig = Rig::new(vec![rtx(7131)]);
    rig.fake
        .set_reply("chat", "The secret heir hides in Stonemere.");
    let ai = rig.ai();
    ai.start();

    let all = lines(&logger);
    let loads: Vec<&Value> = all.iter().filter(|l| l["event"] == "model_load").collect();
    let large = tiers().backend("vulkan").unwrap().tiers[1].clone();
    assert!(all
        .iter()
        .any(|l| l["event"] == "ai_backend" && l["backend"] == "vulkan"));
    assert!(loads.iter().all(|l| l["backend"] == "vulkan"));
    let generation_file = tiers()
        .models
        .iter()
        .find(|m| m.id == large.generation)
        .unwrap()
        .clone();
    let gen_line = loads
        .iter()
        .find(|l| l["role"] == "generation")
        .expect("a model_load line for the generation model");
    assert!(gen_line["path"]
        .as_str()
        .unwrap()
        .ends_with(&generation_file.file));
    assert_eq!(gen_line["size_bytes"], generation_file.size_bytes);
    assert_eq!(gen_line["sha256"], generation_file.sha256.as_str());
    assert!(gen_line["load_ms"].is_u64());
    assert!(loads.iter().any(|l| l["role"] == "embedding"));
    assert!(all
        .iter()
        .any(|l| l["event"] == "ai_self_test" && l["ok"] == true));

    let request = GenerateRequest::chat("chat", vec![Message::user("Where is the heir?")], 64);
    ai.generate(&request, &mut |_| {}, &Cancel::new()).unwrap();
    let all = lines(&logger);
    let generation = all
        .iter()
        .rev()
        .find(|l| l["event"] == "ai_generation")
        .expect("an ai_generation line");
    assert_eq!(generation["kind"], "chat");
    assert_eq!(generation["origin"], "sidecar");
    assert!(generation["tokens"].as_u64().unwrap() > 0);
    assert!(generation["first_token_ms"].is_u64());
    assert!(generation["tokens_per_second"].is_number());
    let text = std::fs::read_to_string(logger.current_path()).unwrap();
    assert!(!text.contains("secret heir"));
    assert!(!text.contains("Where is the heir"));

    logger.set_verbose_ai(true);
    ai.generate(&request, &mut |_| {}, &Cancel::new()).unwrap();
    let text = std::fs::read_to_string(logger.current_path()).unwrap();
    assert!(text.contains("secret heir"));
    assert!(text.contains("Where is the heir"));
}
