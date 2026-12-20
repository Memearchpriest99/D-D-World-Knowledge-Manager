//! A stand-in for llama-server, for the sidecar's end-to-end tests (ticket 30). The sidecar starts it with the
//! arguments it gives the real engine, and it answers the three calls the sidecar makes: GET /health,
//! POST /v1/embeddings and POST /v1/chat/completions (a server-sent event stream).
//!
//! Test-only. It is a binary of the inference package, copied into a test's model folder as the engine, and no
//! installer or app bundle names it (see tests/installer/contents.test.mjs).
//!
//! What it does is set by `fake-engine.conf` beside its executable, one directive per line:
//!   crash_after_ms N            not ready until N ms, then exits with code 3 (a crash during load)
//!   crash_holds_output          with crash_after_ms: first starts a helper that inherits the output pipes and
//!                               outlives this process, so the pipes never reach end of file (ticket 12)
//!   not_ready                   answers /health with 503 (still loading) for ever
//!   hang                        accepts connections and never answers (a load that hangs)
//!   embed_hang                  answers the models' health checks and chat, but never answers an embedding (ticket 34)
//!   chat_hang                   answers health and embeddings, but never answers a chat request (ticket 34)
//!   reply_delay_ms N            waits N ms before each embedding or reply
//!   memory <model file> <MiB>   the device memory it reports while it runs that model file (default 0)
//! The memory is written in bytes to `engine-<port>.mem` beside the executable, where a test's NVML reads it
//! for the servers that are still running.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const MIB: u64 = 1024 * 1024;
const HOLD_OUTPUT_ARG: &str = "--hold-output";

#[derive(Default)]
struct Config {
    crash_after_ms: Option<u64>,
    crash_holds_output: bool,
    not_ready: bool,
    hang: bool,
    embed_hang: bool,
    chat_hang: bool,
    reply_delay_ms: u64,
    /// Bytes reported, by model file name.
    memory: HashMap<String, u64>,
}

impl Config {
    fn parse(text: &str) -> Config {
        let mut config = Config::default();
        for line in text.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["crash_after_ms", ms] => config.crash_after_ms = ms.parse().ok(),
                ["crash_holds_output"] => config.crash_holds_output = true,
                ["not_ready"] => config.not_ready = true,
                ["hang"] => config.hang = true,
                ["embed_hang"] => config.embed_hang = true,
                ["chat_hang"] => config.chat_hang = true,
                ["reply_delay_ms", ms] => config.reply_delay_ms = ms.parse().unwrap_or(0),
                ["memory", file, mib] => {
                    let bytes = mib.parse::<u64>().unwrap_or(0) * MIB;
                    config.memory.insert(file.to_string(), bytes);
                }
                _ => {}
            }
        }
        config
    }
}

fn fail(message: &str) -> ! {
    eprintln!("fake-llama-server: {message}");
    process::exit(2)
}

fn value_of<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1).map(String::as_str)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == HOLD_OUTPUT_ARG) {
        // The helper a crashing engine starts: it only keeps the inherited output pipes open.
        thread::sleep(Duration::from_secs(3600));
        return;
    }
    let port: u16 = value_of(&args, "--port")
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| fail("no --port"));
    let model = value_of(&args, "-m")
        .and_then(|m| Path::new(m).file_name())
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| fail("no executable folder"));
    let text = fs::read_to_string(exe_dir.join("fake-engine.conf")).unwrap_or_default();
    let config = Config::parse(&text);

    let memory = config.memory.get(&model).copied().unwrap_or(0);
    fs::write(
        exe_dir.join(format!("engine-{port}.mem")),
        memory.to_string(),
    )
    .unwrap_or_else(|e| fail(&format!("cannot write the memory report: {e}")));

    if let Some(ms) = config.crash_after_ms {
        let holds_output = config.crash_holds_output;
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(ms));
            if holds_output {
                // Inherits this process's stdout and stderr (the sidecar's pipes) and is not waited for.
                if let Ok(exe) = env::current_exe() {
                    let _ = process::Command::new(exe).arg(HOLD_OUTPUT_ARG).spawn();
                }
            }
            eprintln!("fake-llama-server: crashing at load");
            process::exit(3)
        });
    }
    let ready = config.crash_after_ms.is_none() && !config.not_ready;
    let listener = TcpListener::bind(("127.0.0.1", port))
        .unwrap_or_else(|e| fail(&format!("cannot listen on {port}: {e}")));
    let config = Arc::new(config);
    for stream in listener.incoming().flatten() {
        let config = config.clone();
        thread::spawn(move || serve(stream, &config, ready));
    }
}

fn serve(mut stream: TcpStream, config: &Config, ready: bool) {
    if config.hang {
        // Holds the connection open and never answers.
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    let mut request = String::new();
    if reader.read_line(&mut request).unwrap_or(0) == 0 {
        return;
    }
    let mut words = request.split_whitespace();
    let method = words.next().unwrap_or("").to_string();
    let path = words.next().unwrap_or("").to_string();
    let mut length = 0usize;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) == 0 {
            break;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0u8; length];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let delay = Duration::from_millis(config.reply_delay_ms);
    match (method.as_str(), path.as_str()) {
        ("GET", "/health") if ready => respond(&mut stream, 200, r#"{"status":"ok"}"#),
        ("GET", "/health") => respond(&mut stream, 503, r#"{"error":{"message":"Loading model"}}"#),
        ("POST", "/v1/embeddings") if config.embed_hang => loop {
            thread::sleep(Duration::from_secs(3600));
        },
        ("POST", "/v1/embeddings") => {
            thread::sleep(delay);
            respond(
                &mut stream,
                200,
                r#"{"data":[{"index":0,"embedding":[0.25,-0.5,0.75,0.125]}]}"#,
            );
        }
        ("POST", "/v1/chat/completions") if config.chat_hang => loop {
            thread::sleep(Duration::from_secs(3600));
        },
        ("POST", "/v1/chat/completions") => {
            thread::sleep(delay);
            stream_reply(&mut stream);
        }
        _ => respond(&mut stream, 404, r#"{"error":"not found"}"#),
    }
}

fn respond(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        _ => "Service Unavailable",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
}

/// A chat reply as an event stream: one piece of text, then the end marker. The connection closes after it.
fn stream_reply(stream: &mut TcpStream) {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"Ready.\"}}]}\n\n");
    let _ = stream.write_all(b"data: [DONE]\n\n");
    let _ = stream.flush();
}
