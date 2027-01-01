//! The `requests` and `judge` commands: the request each question sends, written with no model, and replies judged
//! line by line with the rules of a run.
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{
    judge_lines, read_contexts, write_requests, Aid, Answering, BenchError, Contexts,
};

use crate::common::{tiny, tiny_facts};

/// A World folder in `dir` with these facts and questions.
fn folder(dir: &TempDir, name: &str, facts: &Value, questions: &Value) -> PathBuf {
    let folder = dir.path().join(name);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
    fs::write(folder.join("questions.json"), questions.to_string()).unwrap();
    folder
}

fn tiny_questions() -> Value {
    serde_json::from_str(&fs::read_to_string(tiny().join("questions.json")).unwrap()).unwrap()
}

/// A building task that asks for one edit of Vare.
fn building() -> Value {
    json!([{ "id": "b1", "type": "building", "question": "Change the coast.",
             "needs": ["vare"], "expect": { "actions": [
                 { "do": "editNode", "node": "vare" } ] } }])
}

/// The request lines written for `folders`, as JSON values.
fn requests(
    dir: &TempDir,
    folders: &[PathBuf],
    contexts: &Contexts,
    aids: &[Aid],
    answering: Answering,
) -> Vec<Value> {
    let out = dir.path().join("requests.jsonl");
    write_requests(folders, &out, contexts, aids, answering).unwrap();
    fs::read_to_string(&out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The node id of `key` in the tiny World, from the ids of any of its request lines.
fn id_of(lines: &[Value], key: &str) -> i64 {
    lines[0]["ids"][key]
        .as_i64()
        .unwrap_or_else(|| panic!("no Node {key}"))
}

/// The text of the user message of a request line.
fn user(line: &Value) -> &str {
    line["messages"][1]["content"].as_str().unwrap()
}

/// Judges these input lines with the World folders, as `judge_lines` does, and returns the verdicts (the ready line
/// first).
fn judge(folders: &[PathBuf], harness: bool, input: &str) -> Result<Vec<Value>, BenchError> {
    let mut output = Vec::new();
    judge_lines(
        folders,
        harness,
        Cursor::new(input.to_string()),
        &mut output,
    )?;
    Ok(String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect())
}

#[test]
fn each_question_gives_a_line_with_the_request_a_run_sends() {
    let dir = tempfile::tempdir().unwrap();
    let lines = requests(
        &dir,
        &[tiny()],
        &Contexts::default(),
        &[],
        Answering::default(),
    );
    assert_eq!(lines.len(), tiny_questions().as_array().unwrap().len());
    let first = &lines[0];
    assert_eq!(first["world"], json!(tiny().to_string_lossy()));
    assert_eq!(first["id"], "q001");
    assert_eq!(first["type"], "relationship");
    assert_eq!(first["messages"][0]["role"], "system");
    assert_eq!(first["schema"], Value::Null);
    assert!(first["maxTokens"].as_u64().unwrap() > 0);
    assert!(
        user(first).ends_with("Question: Who rules Vare?"),
        "{}",
        user(first)
    );
    assert!(user(first).contains("Queen Ilse"));
    assert_eq!(
        first["ids"].as_object().unwrap().len(),
        tiny_facts()["nodes"].as_array().unwrap().len()
    );
    // Repeatable: the same folders give the same lines.
    assert_eq!(
        lines,
        requests(
            &dir,
            &[tiny()],
            &Contexts::default(),
            &[],
            Answering::default()
        )
    );
}

#[test]
fn contexts_replace_the_context_of_the_questions_they_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut contexts = Contexts::new();
    contexts.insert(
        tiny().to_string_lossy().into_owned(),
        [("q001".to_string(), vec!["ilse".to_string()])]
            .into_iter()
            .collect(),
    );
    let with = requests(&dir, &[tiny()], &contexts, &[], Answering::default());
    let without = requests(
        &dir,
        &[tiny()],
        &Contexts::default(),
        &[],
        Answering::default(),
    );
    assert!(user(&with[0]).contains("Queen Ilse"));
    assert!(!user(&with[0]).contains("Harrow"), "{}", user(&with[0]));
    assert!(user(&without[0]).contains("Harrow"));
    assert_eq!(
        with[1], without[1],
        "a question not named keeps its context"
    );
}

#[test]
fn a_context_key_no_node_has_is_refused_and_no_file_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut contexts = Contexts::new();
    contexts.insert(
        tiny().to_string_lossy().into_owned(),
        [("q001".to_string(), vec!["nobody".to_string()])]
            .into_iter()
            .collect(),
    );
    let out = dir.path().join("requests.jsonl");
    let error = write_requests(&[tiny()], &out, &contexts, &[], Answering::default()).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error}");
    assert!(!out.exists());
}

#[test]
fn a_context_for_a_question_the_folder_does_not_have_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut contexts = Contexts::new();
    contexts.insert(
        tiny().to_string_lossy().into_owned(),
        [("q999".to_string(), vec!["ilse".to_string()])]
            .into_iter()
            .collect(),
    );
    let out = dir.path().join("requests.jsonl");
    let error = write_requests(&[tiny()], &out, &contexts, &[], Answering::default()).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error}");
}

#[test]
fn a_building_task_is_asked_with_its_schema_and_the_answering_rules_reach_questions() {
    let dir = tempfile::tempdir().unwrap();
    let task_folder = folder(&dir, "task", &tiny_facts(), &building());
    let lines = requests(
        &dir,
        &[task_folder],
        &Contexts::default(),
        &[],
        Answering::default(),
    );
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["type"], "building");
    assert!(lines[0]["schema"].is_object());

    let answered = requests(
        &dir,
        &[tiny()],
        &Contexts::default(),
        &[],
        Answering {
            json: true,
            ..Answering::default()
        },
    );
    assert!(answered[0]["schema"].is_object());
    assert!(answered[0]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("three fields"));
}

#[test]
fn a_bad_context_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("contexts.json");
    fs::write(&path, "[1, 2]").unwrap();
    assert!(matches!(read_contexts(&path), Err(BenchError::Json(_, _))));
    let path: &Path = &dir.path().join("missing.json");
    assert!(matches!(read_contexts(path), Err(BenchError::Io(_, _))));
}

#[test]
fn judge_gives_the_ready_line_then_one_verdict_per_reply() {
    let dir = tempfile::tempdir().unwrap();
    let task_folder = folder(&dir, "task", &tiny_facts(), &building());
    let lines = requests(
        &dir,
        &[tiny()],
        &Contexts::default(),
        &[],
        Answering::default(),
    );
    let vare = id_of(&lines, "vare");
    let ilse = id_of(&lines, "ilse");
    let task_lines = requests(
        &dir,
        std::slice::from_ref(&task_folder),
        &Contexts::default(),
        &[],
        Answering::default(),
    );
    assert_eq!(task_lines[0]["ids"]["vare"], vare);
    let good_edit = json!({ "found": [vare], "reply": "Changed.",
        "steps": [{ "do": "editNode", "field": "hook", "node": vare, "value": "Changed." }] });
    let input = [
        json!({ "world": task_folder.to_string_lossy(), "id": "b1", "reply": good_edit.to_string(), "context": [] }).to_string(),
        json!({ "world": tiny().to_string_lossy(), "id": "q001", "reply": format!("Queen Ilse [{ilse}]."), "context": ["ilse"] }).to_string(),
        json!({ "world": tiny().to_string_lossy(), "id": "q001", "reply": "Queen Ilse.", "context": ["ilse"] }).to_string(),
        "not json".to_string(),
        json!({ "world": tiny().to_string_lossy(), "id": "q404", "reply": "x", "context": [] }).to_string(),
    ]
    .join("\n");
    let folders = [task_folder, tiny()];
    let out = judge(&folders, false, &input).unwrap();
    assert_eq!(out[0], json!({ "ready": 2 }));
    let task = &out[1];
    assert_eq!(task["id"], "b1");
    assert_eq!(task["correct"], true, "{task}");
    assert_eq!(
        (task["expected"].as_u64(), task["matched"].as_u64()),
        (Some(1), Some(1))
    );
    assert_eq!(out[2]["correct"], true, "{}", out[2]);
    assert_eq!(
        (out[2]["expected"].as_u64(), out[2]["matched"].as_u64()),
        (Some(0), Some(0))
    );
    assert_eq!(out[3]["correct"], false);
    assert!(out[2].get("leaks").is_none(), "{}", out[2]);
    assert!(!out[3]["failures"].as_array().unwrap().is_empty());
    assert!(out[4]["error"].is_string());
    assert!(out[5]["error"].as_str().unwrap().contains("q404"));
    assert_eq!(out.len(), 6);
}

#[test]
fn the_harness_repairs_a_building_reply_and_a_citation_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let task_folder = folder(&dir, "task", &tiny_facts(), &building());
    let folders = [task_folder.clone(), tiny()];
    let titled = json!({ "found": [], "reply": "Changed.",
        "steps": [{ "do": "editNode", "field": "hook", "node": "Vare", "value": "Changed." }] });
    let input = json!({ "world": task_folder.to_string_lossy(), "id": "b1", "reply": titled.to_string(), "context": [] }).to_string();
    let plain = judge(&folders, false, &input).unwrap();
    assert_eq!(plain[1]["correct"], false, "{}", plain[1]);
    let repaired = judge(&folders, true, &input).unwrap();
    assert_eq!(repaired[1]["correct"], true, "{}", repaired[1]);

    let named = json!({ "world": tiny().to_string_lossy(), "id": "q001", "reply": "Queen Ilse.", "context": ["ilse"] }).to_string();
    assert_eq!(judge(&folders, false, &named).unwrap()[1]["correct"], false);
    assert_eq!(judge(&folders, true, &named).unwrap()[1]["correct"], true);
}
