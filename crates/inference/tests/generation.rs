//! Streaming, cancel, queueing and crash handling over the fake backend.
mod support;

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use inference::{
    AiError, AiState, Cancel, GenerateRequest, Message, Priority, Scripted, Unavailable,
};
use support::{rtx, Rig};

fn chat(kind: &str) -> GenerateRequest {
    GenerateRequest::chat(kind, vec![Message::user("Who rules Khazan?")], 64)
}

fn slow(text: &str, ms: u64) -> Scripted {
    Scripted::Slow {
        text: text.into(),
        per_token: Duration::from_millis(ms),
    }
}

#[test]
fn a_reply_streams_piece_by_piece() {
    let rig = Rig::new(vec![rtx(7131)]);
    rig.fake
        .set_reply("chat", "King Aldric rules from the Iron Hall.");
    let ai = rig.ai();
    ai.start();
    let mut pieces = Vec::new();
    let reply = ai
        .generate(
            &chat("chat"),
            &mut |t| pieces.push(t.to_string()),
            &Cancel::new(),
        )
        .unwrap();
    assert!(pieces.len() > 1);
    assert_eq!(pieces.concat(), "King Aldric rules from the Iron Hall.");
    assert_eq!(reply.text, "King Aldric rules from the Iron Hall.");
    assert!(!reply.cancelled);
}

#[test]
fn the_fake_shows_the_temperature_of_each_request() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    let warm = GenerateRequest {
        temperature: Some(0.3),
        ..chat("warm")
    };
    for request in [&warm, &chat("unset")] {
        ai.generate(request, &mut |_| {}, &Cancel::new()).unwrap();
    }
    let seen: Vec<_> = rig
        .fake
        .requests()
        .into_iter()
        .filter(|r| r.kind != "self-test")
        .map(|r| (r.kind, r.temperature))
        .collect();
    assert_eq!(
        seen,
        [("warm".to_string(), Some(0.3)), ("unset".to_string(), None)]
    );
}

#[test]
fn cancel_stops_a_slow_reply_and_keeps_what_arrived() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = Arc::new(rig.ai());
    ai.start();
    rig.fake
        .push_reply(slow("one two three four five six seven eight nine ten", 50));
    let cancel = Cancel::new();
    let canceller = {
        let cancel = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(120));
            cancel.cancel();
        })
    };
    let reply = ai.generate(&chat("chat"), &mut |_| {}, &cancel).unwrap();
    canceller.join().unwrap();
    assert!(reply.cancelled);
    assert!(!reply.text.is_empty());
    assert!(reply.text.len() < "one two three four five six seven eight nine ten".len());
    // The engine is still usable after a cancel.
    assert_eq!(ai.status().state, AiState::Ready);
}

#[test]
fn generations_run_one_at_a_time_in_arrival_order() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = Arc::new(rig.ai());
    ai.start();
    for _ in 0..3 {
        rig.fake.push_reply(slow("a b c", 30));
    }
    let finished = Arc::new(Mutex::new(Vec::new()));
    let mut handles = Vec::new();
    for kind in ["first", "second", "third"] {
        let ai = ai.clone();
        let finished = finished.clone();
        handles.push(thread::spawn(move || {
            ai.generate(&chat(kind), &mut |_| {}, &Cancel::new())
                .unwrap();
            finished.lock().unwrap().push(kind);
        }));
        thread::sleep(Duration::from_millis(20));
    }
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(*finished.lock().unwrap(), ["first", "second", "third"]);
    let started: Vec<String> = rig
        .fake
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("generate:") && c != "generate:self-test")
        .collect();
    assert_eq!(
        started,
        ["generate:first", "generate:second", "generate:third"]
    );
}

#[test]
fn background_embedding_yields_to_a_foreground_request() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = Arc::new(rig.ai());
    ai.start();
    rig.fake.push_reply(slow("a b c d", 40));
    let busy = {
        let ai = ai.clone();
        thread::spawn(move || ai.generate(&chat("busy"), &mut |_| {}, &Cancel::new()))
    };
    thread::sleep(Duration::from_millis(30));
    let background = {
        let ai = ai.clone();
        thread::spawn(move || ai.embed("The Iron Hall", Priority::Background))
    };
    thread::sleep(Duration::from_millis(30));
    let foreground = {
        let ai = ai.clone();
        thread::spawn(move || ai.generate(&chat("foreground"), &mut |_| {}, &Cancel::new()))
    };
    busy.join().unwrap().unwrap();
    foreground.join().unwrap().unwrap();
    background.join().unwrap().unwrap();
    let order: Vec<String> = rig
        .fake
        .calls()
        .into_iter()
        .skip_while(|c| c != "generate:busy")
        .collect();
    assert_eq!(order, ["generate:busy", "generate:foreground", "embed"]);
}

#[test]
fn a_sidecar_crash_leaves_the_world_open_and_marks_ai_unavailable() {
    let rig = Rig::new(vec![rtx(7131)]);
    let world = rig.dir.path().join("Crash.world");
    world_engine::create_world(&world, "Crash").unwrap();
    world_engine::create_node(&world, "The Iron Hall").unwrap();
    let revision = world_engine::world_revision(&world).unwrap();

    let ai = rig.ai();
    ai.start();
    rig.fake.push_reply(Scripted::Crash);
    let err = ai
        .generate(&chat("chat"), &mut |_| {}, &Cancel::new())
        .unwrap_err();
    assert!(matches!(err, AiError::Backend(_)));
    let status = ai.status();
    assert_eq!(status.state, AiState::Unavailable);
    assert!(matches!(
        status.unavailable,
        Some(Unavailable::Crashed { .. })
    ));

    assert_eq!(world_engine::world_revision(&world).unwrap(), revision);
    assert_eq!(world_engine::list_nodes(&world).unwrap().len(), 1);
    // Checking again restarts the engine.
    assert_eq!(ai.recheck().state, AiState::Ready);
}

#[test]
fn generating_while_ai_is_unavailable_is_refused_with_the_reason() {
    let rig = Rig::new(vec![]);
    let ai = rig.ai();
    ai.start();
    let err = ai
        .generate(&chat("chat"), &mut |_| {}, &Cancel::new())
        .unwrap_err();
    assert_eq!(err, AiError::Unavailable(Some(Unavailable::NoGpu)));
}
