//! A stand-in for GitHub's release API, for tests of the updater and of what drives it. Only
//! with the `testing` feature; nothing here ships.

#![allow(clippy::missing_panics_doc)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};

/// The platform key the planted releases build for.
pub const KEY: &str = "test-platform";

#[derive(Clone)]
pub enum Reply {
    Body(Vec<u8>),
    Redirect(String),
    Status(u16),
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub path: String,
    pub auth: Option<String>,
}

/// An HTTP server on `listener` answering `routes` by path (with query), recording requests.
fn serve(listener: TcpListener, routes: HashMap<String, Reply>) -> Arc<Mutex<Vec<Seen>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let path = line.split_whitespace().nth(1).unwrap_or("").to_owned();
            let mut auth = None;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
                    break;
                }
                if let Some((name, value)) = header.split_once(':')
                    && name.eq_ignore_ascii_case("authorization")
                {
                    auth = Some(value.trim().to_owned());
                }
            }
            log.lock().unwrap().push(Seen {
                path: path.clone(),
                auth,
            });
            let (status, extra, body) = match routes.get(&path) {
                Some(Reply::Body(b)) => ("200 OK".to_owned(), String::new(), b.clone()),
                Some(Reply::Redirect(to)) => (
                    "302 Found".to_owned(),
                    format!("Location: {to}\r\n"),
                    vec![],
                ),
                Some(Reply::Status(s)) => (format!("{s} Error"), String::new(), vec![]),
                None => ("404 Not Found".to_owned(), String::new(), vec![]),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    seen
}

fn bound() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    (listener, base)
}

pub fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut out);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .unix_permissions(0o755);
    for (name, bytes) in files {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
    out.into_inner()
}

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A release to plant: its version, its archive, and how its manifest describes the archive.
pub struct Planted {
    pub version: &'static str,
    /// The archive's file name: whatever the release chooses.
    pub asset: String,
    pub archive: Vec<u8>,
    pub digest: Option<String>,
    pub size: Option<u64>,
    pub platforms: Vec<&'static str>,
    pub manifest_version: u32,
    pub with_manifest: bool,
    pub draft: bool,
}

impl Planted {
    pub fn new(version: &'static str) -> Self {
        let archive = zip_of(&[
            ("hata.exe", format!("editor {version}").as_bytes()),
            ("data/readme.txt", b"hi"),
        ]);
        Planted {
            version,
            asset: format!("hata-{version}-test.zip"),
            digest: Some(sha256(&archive)),
            size: Some(archive.len() as u64),
            archive,
            platforms: vec![KEY],
            manifest_version: 1,
            with_manifest: true,
            draft: false,
        }
    }
}

/// A server that answers like GitHub for the releases `releases`, on two ports of 127.0.0.1:
/// the API, and the files the API's asset addresses redirect to. Its repository is `o/r`.
pub struct FakeGitHub {
    /// The API's base address, for [`crate::github::GitHub::with_api`].
    pub api: String,
    pub api_log: Arc<Mutex<Vec<Seen>>>,
    pub files_log: Arc<Mutex<Vec<Seen>>>,
}

/// The repository a [`FakeGitHub`] serves.
pub const REPO: &str = "o/r";

impl FakeGitHub {
    pub fn start(releases: &[Planted]) -> Self {
        let (files_listener, files_base) = bound();
        let (api_listener, api_base) = bound();
        let (mut files, mut api, mut listed) = (HashMap::new(), HashMap::new(), Vec::new());
        for (i, r) in releases.iter().enumerate() {
            let manifest = serde_json::json!({
                "format": "hata.release",
                "version": r.manifest_version,
                "release": r.version,
                "channel": "alpha",
                "notes": format!("notes of {}", r.version),
                "components": [{
                    "id": "editor",
                    "platforms": r.platforms,
                    "asset": r.asset,
                    "size": r.size.unwrap_or(0),
                    "sha256": r.digest,
                    "archive": "zip",
                    "run": "hata.exe",
                }],
            });
            // GitHub's shape: the API address of a file redirects to another host that serves it.
            let mut assets = Vec::new();
            let mut file = |kind: &str, name: &str, bytes: Vec<u8>| {
                let blob = format!("/blob/{i}/{kind}");
                let path = format!("/repos/o/r/releases/assets/{i}{kind}");
                api.insert(path.clone(), Reply::Redirect(format!("{files_base}{blob}")));
                files.insert(blob.clone(), Reply::Body(bytes.clone()));
                assets.push(serde_json::json!({
                    "name": name,
                    "url": format!("{api_base}{path}"),
                    "browser_download_url": format!("{files_base}{blob}"),
                    "size": bytes.len(),
                }));
            };
            if r.with_manifest {
                file(
                    "m",
                    "hata-manifest.json",
                    serde_json::to_vec(&manifest).unwrap(),
                );
            }
            file("a", &r.asset, r.archive.clone());
            listed.push(serde_json::json!({
                "tag_name": format!("v{}", r.version),
                "prerelease": r.version.contains('-'),
                "draft": r.draft,
                "assets": assets,
            }));
        }
        api.insert(
            "/repos/o/r/releases?per_page=100&page=1".to_owned(),
            Reply::Body(serde_json::to_vec(&listed).unwrap()),
        );
        api.insert(
            "/repos/o/r/releases/assets/missing".to_owned(),
            Reply::Status(404),
        );
        let files_log = serve(files_listener, files);
        let api_log = serve(api_listener, api);
        FakeGitHub {
            api: api_base,
            api_log,
            files_log,
        }
    }
}
