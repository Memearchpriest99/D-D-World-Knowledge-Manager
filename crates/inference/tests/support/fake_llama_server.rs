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
//!   port_taken N                the first N starts from this folder find their port taken (ticket 11)
//!   memory <model file> <MiB>   the device memory it reports while it runs that model file (default 0)
//! The memory is written in bytes to `engine-<port>.mem` beside the executable, where a test's NVML reads it
//! for the servers that are still running.
//!
//! Every chat request's body is appended to `chats.log` beside the executable, one line of JSON each.
//!
//! Every start appends a line to `starts.log` beside the executable. A port that cannot be bound is reported as
//! llama-server b12900 reports it: "couldn't bind HTTP server socket" on stderr and exit code 1.

use std::collections::HashMap;
use std::env;
use std::fs::{self, OpenOptions};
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
    port_taken: usize,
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
                ["port_taken", n] => config.port_taken = n.parse().unwrap_or(0),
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

/// Records this start in `starts.log` and returns how many there have been. The sidecar starts its engines one
/// after another, so the count needs no lock.
fn record_start(exe_dir: &Path) -> usize {
    let path = exe_dir.join("starts.log");
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut log| writeln!(log, "start"))
        .unwrap_or_else(|e| fail(&format!("cannot record the start: {e}")));
    fs::read_to_string(&path).map_or(0, |text| text.lines().count())
}

/// Appends a chat request's body to `chats.log`, before the reply, so a test that has the reply can read it.
fn record_chat(path: &Path, body: &[u8]) {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut log| writeln!(log, "{}", String::from_utf8_lossy(body)))
        .unwrap_or_else(|e| fail(&format!("cannot record the chat request: {e}")));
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
    // Held until the process ends, so the bind below fails as it does when another socket has the port.
    let _taken = (record_start(&exe_dir) <= config.port_taken)
        .then(|| TcpListener::bind(("127.0.0.1", port)));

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
    let listener = TcpListener::bind(("127.0.0.1", port)).unwrap_or_else(|_| {
        eprintln!("couldn't bind HTTP server socket, hostname: 127.0.0.1, port: {port}");
        process::exit(1)
    });
    // Only an engine that has its port reports memory.
    let memory = config.memory.get(&model).copied().unwrap_or(0);
    fs::write(
        exe_dir.join(format!("engine-{port}.mem")),
        memory.to_string(),
    )
    .unwrap_or_else(|e| fail(&format!("cannot write the memory report: {e}")));
    let config = Arc::new(config);
    let chats = exe_dir.join("chats.log");
    for stream in listener.incoming().flatten() {
        let config = config.clone();
        let chats = chats.clone();
        thread::spawn(move || serve(stream, &config, ready, &chats));
    }
}

fn serve(mut stream: TcpStream, config: &Config, ready: bool, chats: &Path) {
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
            record_chat(chats, &body);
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
