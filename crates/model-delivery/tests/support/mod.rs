//! Shared helpers: a local fake release server with scripted faults, and a small tier file and asset
//! manifest whose "models" are a few hundred kilobytes of known bytes.
#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};

use model_delivery::{AssetFile, AssetManifest, Part};
use serde_json::json;
use sha2::{Digest, Sha256};
use world_engine::{BackendTiers, Measured, Model, ModelTier, ModelTiers};

pub const MIB: u64 = 1024 * 1024;

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Deterministic bytes that differ by seed.
pub fn content(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| {
            (i as u32)
                .wrapping_mul(31)
                .wrapping_add(u32::from(seed) * 7) as u8
        })
        .collect()
}

/// What the server does with the next request for a path.
#[derive(Clone, Debug)]
pub enum Fault {
    /// Sends the headers and this many body bytes, then closes the connection.
    DropAfter(usize),
    /// Sends the body with one byte changed.
    Corrupt,
    /// Answers 200 with the whole body, ignoring Range.
    IgnoreRange,
    /// Answers with this status and no body.
    Status(u16),
    /// Answers 200 with an empty body (Content-Length: 0).
    EmptyBody,
    /// Answers 200 from the start, ignoring Range, and closes after this many body bytes.
    RestartDropAfter(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub path: String,
    pub range_start: Option<u64>,
}

#[derive(Default)]
struct State {
    files: HashMap<String, Vec<u8>>,
    faults: HashMap<String, VecDeque<Fault>>,
    requests: Vec<Request>,
}

/// A fake release server on 127.0.0.1 that serves parts with Range support.
pub struct Server {
    pub base_url: String,
    state: Arc<Mutex<State>>,
}

impl Server {
    pub fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}/releases", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = shared.clone();
                std::thread::spawn(move || serve(stream, &shared));
            }
        });
        Server { base_url, state }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn put(&self, name: &str, bytes: Vec<u8>) {
        self.lock().files.insert(format!("/releases/{name}"), bytes);
    }

    pub fn fault(&self, name: &str, fault: Fault) {
        self.lock()
            .faults
            .entry(format!("/releases/{name}"))
            .or_default()
            .push_back(fault);
    }

    pub fn requests(&self) -> Vec<Request> {
        self.lock().requests.clone()
    }

    /// Requests for one part name.
    pub fn requests_for(&self, name: &str) -> Vec<Request> {
        let path = format!("/releases/{name}");
        self.requests()
            .into_iter()
            .filter(|r| r.path == path)
            .collect()
    }
}

fn serve(stream: TcpStream, state: &Mutex<State>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
    let mut range_start = None;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
            break;
        }
        let lower = header.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("range:") {
            range_start = value
                .trim()
                .strip_prefix("bytes=")
                .and_then(|v| v.trim_end_matches('-').parse::<u64>().ok());
        }
    }
    let (body, fault) = {
        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
        s.requests.push(Request {
            path: path.clone(),
            range_start,
        });
        let fault = s.faults.get_mut(&path).and_then(|q| q.pop_front());
        (s.files.get(&path).cloned(), fault)
    };
    let mut out = stream;
    let Some(mut body) = body else {
        let _ = out
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    };
    if let Some(Fault::Status(code)) = fault {
        let _ = write!(
            out,
            "HTTP/1.1 {code} Scripted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        return;
    }
    if let Some(Fault::EmptyBody) = fault {
        let _ = out.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
        );
        return;
    }
    if let Some(Fault::Corrupt) = fault {
        let i = body.len() / 2;
        body[i] ^= 0xff;
    }
    let total = body.len() as u64;
    let honour_range = !matches!(fault, Some(Fault::IgnoreRange | Fault::RestartDropAfter(_)));
    let (status, start) = match range_start {
        Some(start) if honour_range && start < total => ("206 Partial Content", start),
        Some(_) if honour_range => {
            let _ = write!(
                out,
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            return;
        }
        _ => ("200 OK", 0),
    };
    let slice = &body[start as usize..];
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n",
        slice.len()
    );
    if status.starts_with("206") {
        head.push_str(&format!(
            "Content-Range: bytes {start}-{}/{total}\r\n",
            total - 1
        ));
    }
    head.push_str("\r\n");
    if out.write_all(head.as_bytes()).is_err() {
        return;
    }
    let send = match fault {
        Some(Fault::DropAfter(n) | Fault::RestartDropAfter(n)) => &slice[..n.min(slice.len())],
        _ => slice,
    };
    let _ = out.write_all(send);
    let _ = out.flush();
}

/// One fake model: its tier-file entry, its bytes and its parts.
pub struct FakeModel {
    pub model: Model,
    /// Its footprint on the fake backend (ticket 07: measurements are per backend).
    pub measured: Measured,
    pub bytes: Vec<u8>,
    pub part_size: usize,
}

impl FakeModel {
    pub fn new(id: &str, role: &str, len: usize, seed: u8, part_size: usize) -> FakeModel {
        let bytes = content(len, seed);
        let footprint = len as u64;
        FakeModel {
            model: Model {
                id: id.into(),
                role: role.into(),
                family: "Fake".into(),
                parameters: "0B".into(),
                quantisation: "Q4_K_M".into(),
                file: format!("{id}.gguf"),
                size_bytes: len as u64,
                sha256: sha256(&bytes),
                licence: "Apache-2.0".into(),
                source: "test".into(),
                dimensions: None,
                context_length: 4096,
                evaluation: None,
                note: None,
            },
            measured: Measured {
                weights_bytes: footprint,
                kv_bytes: 0,
                compute_bytes: 0,
                footprint_bytes: footprint,
                host_bytes: 0,
            },
            bytes,
            part_size,
        }
    }

    pub fn part_names(&self) -> Vec<String> {
        (0..self.bytes.len().div_ceil(self.part_size))
            .map(|i| format!("{}.part{}", self.model.file, i + 1))
            .collect()
    }

    pub fn asset(&self) -> AssetFile {
        let parts = self
            .bytes
            .chunks(self.part_size)
            .zip(self.part_names())
            .map(|(chunk, name)| Part {
                name,
                url: None,
                size_bytes: chunk.len() as u64,
                sha256: sha256(chunk),
            })
            .collect();
        AssetFile {
            path: format!("models/{}", self.model.file),
            size_bytes: self.bytes.len() as u64,
            sha256: self.model.sha256.clone(),
            licence: self.model.licence.clone(),
            source: None,
            provenance: None,
            model: Some(self.model.id.clone()),
            backend: None,
            parts,
        }
    }

    /// Puts every part on the server.
    pub fn publish(&self, server: &Server) {
        for (chunk, name) in self.bytes.chunks(self.part_size).zip(self.part_names()) {
            server.put(&name, chunk.to_vec());
        }
    }
}

/// Two tiers sharing one embedding model, with footprints in MiB so GPU budgets are easy to read: small
/// needs 400 MiB of budget (800 MiB free), large 600 MiB (1200 MiB free).
pub struct Fixture {
    pub small: FakeModel,
    pub large: FakeModel,
    pub embedding: FakeModel,
    pub engine: AssetFile,
    pub engine_bytes: Vec<u8>,
}

impl Fixture {
    pub fn new() -> Fixture {
        let mut small = FakeModel::new("gen-small", "generation", 300_000, 1, 100_000);
        let mut large = FakeModel::new("gen-large", "generation", 500_000, 2, 128_000);
        let mut embedding = FakeModel::new("embed", "embedding", 120_000, 3, 120_000);
        // Footprints the budget reads (the bytes on disk stay small).
        for (m, mib) in [(&mut small, 300), (&mut large, 500), (&mut embedding, 100)] {
            m.measured.weights_bytes = mib * MIB;
            m.measured.footprint_bytes = mib * MIB;
        }
        let engine_bytes = content(40_000, 9);
        let engine = AssetFile {
            path: format!("bin/{}", server_exe()),
            size_bytes: engine_bytes.len() as u64,
            sha256: sha256(&engine_bytes),
            licence: "MIT".into(),
            model: None,
            backend: Some("vulkan".into()),
            source: None,
            provenance: None,
            parts: vec![Part {
                name: "engine-server.bin".into(),
                url: None,
                size_bytes: engine_bytes.len() as u64,
                sha256: sha256(&engine_bytes),
            }],
        };
        Fixture {
            small,
            large,
            embedding,
            engine,
            engine_bytes,
        }
    }

    pub fn tiers(&self) -> ModelTiers {
        let tier = |id: &str, gen: &FakeModel| {
            let footprint = gen.measured.footprint_bytes + self.embedding.measured.footprint_bytes;
            ModelTier {
                id: id.into(),
                label: format!("{}{}", id[..1].to_uppercase(), &id[1..]),
                generation: gen.model.id.clone(),
                embedding: self.embedding.model.id.clone(),
                context_length: 4096,
                pinned_rules_tokens: 384,
                footprint_bytes: footprint,
                min_free_vram_bytes: footprint * 2,
            }
        };
        let measured = [&self.small, &self.large, &self.embedding]
            .iter()
            .map(|m| (m.model.id.clone(), m.measured.clone()))
            .collect();
        ModelTiers {
            schema_version: 2,
            budget_percent: 50,
            hard_cap_bytes: 4096 * MIB,
            models: vec![
                self.small.model.clone(),
                self.large.model.clone(),
                self.embedding.model.clone(),
            ],
            backends: vec![BackendTiers {
                cuda_version: None,
                id: "vulkan".into(),
                label: "Vulkan".into(),
                server_device: "Vulkan0".into(),
                visible_devices_env: "GGML_VK_VISIBLE_DEVICES".into(),
                measured_with: json!({}),
                measured,
                tiers: vec![tier("small", &self.small), tier("large", &self.large)],
            }],
        }
    }

    pub fn manifest(&self, base_url: &str) -> AssetManifest {
        AssetManifest {
            schema_version: 2,
            base_url: base_url.into(),
            files: vec![
                self.engine.clone(),
                self.small.asset(),
                self.large.asset(),
                self.embedding.asset(),
            ],
        }
    }

    /// The manifest with licence texts beside the small model and the engine (ADR 0013).
    pub fn manifest_with_notices(&self, base_url: &str) -> AssetManifest {
        let mut manifest = self.manifest(base_url);
        manifest.files.push(notice(
            "models/LICENSE-gen-small.txt",
            Some("gen-small"),
            None,
            "Apache-2.0",
            MODEL_NOTICE,
        ));
        manifest.files.push(notice(
            "bin/LICENSE",
            None,
            Some("vulkan"),
            "MIT",
            ENGINE_NOTICE,
        ));
        manifest
    }

    /// A server with every part published.
    pub fn server(&self) -> Server {
        let server = Server::start();
        for m in [&self.small, &self.large, &self.embedding] {
            m.publish(&server);
        }
        server.put("engine-server.bin", self.engine_bytes.clone());
        server
    }
}

pub const MODEL_NOTICE: &[u8] = b"Apache License, Version 2.0 (test text)";
pub const ENGINE_NOTICE: &[u8] = b"MIT License (test text)";

/// A licence or notice text as the manifest pins it: one part named after the file.
pub fn notice(
    path: &str,
    model: Option<&str>,
    backend: Option<&str>,
    licence: &str,
    text: &[u8],
) -> AssetFile {
    AssetFile {
        path: path.into(),
        size_bytes: text.len() as u64,
        sha256: sha256(text),
        licence: licence.into(),
        model: model.map(Into::into),
        backend: backend.map(Into::into),
        source: None,
        provenance: None,
        parts: vec![Part {
            name: path.rsplit('/').next().unwrap_or_default().into(),
            url: None,
            size_bytes: text.len() as u64,
            sha256: sha256(text),
        }],
    }
}

pub fn server_exe() -> &'static str {
    if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    }
}
