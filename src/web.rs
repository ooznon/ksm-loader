// web.rs — ksm-loader web app: a localhost page to browse ksm.dev songs
// (jacket art + music preview) and install them into the K-Shoot MANIA v2
// songs folder with one click. Served by the same single exe.
// HTTP layer: tiny_http (proper keep-alive, framing, partial-read handling).

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tiny_http::{Header, Response, Server};

use crate::nautica;

const INDEX_HTML: &str = include_str!("web/index.html");

#[derive(Clone)]
struct Job {
    song_id: String,
    title: String,
    status: String, // running | done | error
    message: String,
}

struct AppState {
    songs_dir: Mutex<Option<PathBuf>>,
    jobs: Mutex<HashMap<u64, Job>>,
    next_job: AtomicU64,
}

pub fn serve(songs_dir: Option<PathBuf>, port: u16) -> Result<(), String> {
    // resolve the songs folder: flag > config > native folder picker
    let resolved = match songs_dir {
        Some(d) => {
            if !d.exists() {
                std::fs::create_dir_all(&d).map_err(|e| format!("cannot create {}: {}", d.display(), e))?;
            }
            crate::save_songs_dir(&d);
            Some(d)
        }
        None => match crate::load_songs_dir() {
            Some(d) => Some(d),
            None => {
                println!("Pick your K-Shoot MANIA v2 \"songs\" folder (downloads land there).");
                let picked = rfd::FileDialog::new()
                    .set_title("Select your K-Shoot MANIA songs folder")
                    .pick_folder();
                match picked {
                    Some(p) => {
                        crate::save_songs_dir(&p);
                        Some(p)
                    }
                    None => None, // server still starts; UI asks for the folder
                }
            }
        },
    };

    let state = Arc::new(AppState {
        songs_dir: Mutex::new(resolved),
        jobs: Mutex::new(HashMap::new()),
        next_job: AtomicU64::new(1),
    });

    let server = Server::http(("127.0.0.1", port))
        .map_err(|e| format!("cannot listen on port {}: {}", port, e))?;
    let url = format!("http://127.0.0.1:{}", port);
    println!("ksm-loader web app running: {}", url);
    if let Some(d) = state.songs_dir.lock().unwrap().as_ref() {
        println!("Songs folder: {}", d.display());
    } else {
        println!("Songs folder: not set yet (choose it in the page header)");
    }
    println!("Close this window (or press Ctrl+C) to stop the server.");

    // open the browser
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", &url])
        .spawn();

    for request in server.incoming_requests() {
        let st = Arc::clone(&state);
        std::thread::spawn(move || handle_request(request, st));
    }
    Ok(())
}

// ---------------------------------------------------------------- routing

type Reply = (u16, &'static str, Vec<u8>);

fn handle_request(mut request: tiny_http::Request, state: Arc<AppState>) {
    let method = request.method().as_str().to_string();
    let url = request.url().to_string();
    println!("[web] {} {}", method, url);
    let (path, query) = split_path_query(&url);
    let params = parse_query(&query);

    // read POST body (tiny_http handles Content-Length / chunked for us)
    let body: Value = if method == "POST" {
        let mut buf = Vec::new();
        let _ = request.as_reader().take(1024 * 1024).read_to_end(&mut buf);
        serde_json::from_slice(&buf).unwrap_or(Value::Null)
    } else {
        Value::Null
    };

    let reply: Reply = match (method.as_str(), path.as_str()) {
        ("GET", "/") => (200, "text/html; charset=utf-8", INDEX_HTML.as_bytes().to_vec()),
        ("GET", "/favicon.ico") => (204, "text/plain", Vec::new()),
        ("GET", "/api/search") => {
            let q = params.get("q").cloned().unwrap_or_default();
            let page: u32 = params.get("page").and_then(|p| p.parse().ok()).unwrap_or(1);
            let api_path = if q.trim().is_empty() {
                format!("/app/songs?page={}", page.max(1))
            } else {
                format!("/app/songs?q={}&page={}", nautica::percent_encode(&q), page.max(1))
            };
            match nautica::raw_api(&api_path) {
                Ok(body) => (200, "application/json; charset=utf-8", body.into_bytes()),
                Err(e) => (
                    502,
                    "application/json; charset=utf-8",
                    json!({ "error": e }).to_string().into_bytes(),
                ),
            }
        }
        ("GET", "/api/config") => {
            let dir = state.songs_dir.lock().unwrap().clone();
            let dir_str = dir.map(|d| d.display().to_string()).unwrap_or_default();
            (
                200,
                "application/json; charset=utf-8",
                json!({ "songs_dir": dir_str }).to_string().into_bytes(),
            )
        }
        ("POST", "/api/config") => {
            let raw = body.get("songs_dir").and_then(|v| v.as_str()).unwrap_or("");
            if raw.trim().is_empty() {
                *state.songs_dir.lock().unwrap() = None;
                (200, "application/json; charset=utf-8", b"{\"ok\":true}".to_vec())
            } else {
                let p = PathBuf::from(raw);
                if !p.exists() {
                    if let Err(e) = std::fs::create_dir_all(&p) {
                        return finish(
                            request,
                            (
                                400,
                                "application/json; charset=utf-8",
                                json!({ "error": format!("cannot create folder: {}", e) })
                                    .to_string()
                                    .into_bytes(),
                            ),
                        );
                    }
                }
                crate::save_songs_dir(&p);
                *state.songs_dir.lock().unwrap() = Some(p);
                (200, "application/json; charset=utf-8", b"{\"ok\":true}".to_vec())
            }
        }
        ("GET", "/api/install") => {
            let id = params.get("id").cloned().unwrap_or_default();
            let force = params.get("force").map(|f| f == "1").unwrap_or(false);
            if id.trim().is_empty() {
                (
                    400,
                    "application/json; charset=utf-8",
                    json!({ "error": "missing song id" }).to_string().into_bytes(),
                )
            } else {
                let dir = state.songs_dir.lock().unwrap().clone();
                match dir {
                    None => (
                        400,
                        "application/json; charset=utf-8",
                        json!({ "error": "no songs folder configured" }).to_string().into_bytes(),
                    ),
                    Some(dir) => {
                        let job_id = state.next_job.fetch_add(1, Ordering::SeqCst);
                        state.jobs.lock().unwrap().insert(
                            job_id,
                            Job {
                                song_id: id.clone(),
                                title: id.clone(),
                                status: "running".into(),
                                message: String::new(),
                            },
                        );
                        let st = Arc::clone(&state);
                        std::thread::spawn(move || {
                            let result = nautica::fetch_song(&id).and_then(|song| {
                                let dest = nautica::install_song(&song, &dir, force)?;
                                Ok((song.title.clone(), dest))
                            });
                            let mut jobs = st.jobs.lock().unwrap();
                            if let Some(job) = jobs.get_mut(&job_id) {
                                match result {
                                    Ok((title, _dest)) => {
                                        job.title = title;
                                        job.status = "done".into();
                                        job.message = "installed".into();
                                    }
                                    Err(e) => {
                                        job.status = "error".into();
                                        job.message = e;
                                    }
                                }
                            }
                            if jobs.len() > 100 {
                                let cutoff = job_id.saturating_sub(50);
                                jobs.retain(|k, _| *k > cutoff);
                            }
                        });
                        (
                            200,
                            "application/json; charset=utf-8",
                            json!({ "ok": true, "job": job_id }).to_string().into_bytes(),
                        )
                    }
                }
            }
        }
        ("GET", "/api/jobs") => {
            let jobs = state.jobs.lock().unwrap();
            let mut map = serde_json::Map::new();
            for (k, v) in jobs.iter() {
                map.insert(
                    k.to_string(),
                    json!({
                        "song_id": v.song_id,
                        "title": v.title,
                        "status": v.status,
                        "message": v.message
                    }),
                );
            }
            (
                200,
                "application/json; charset=utf-8",
                Value::Object(map).to_string().into_bytes(),
            )
        }
        ("GET", "/api/installed") => {
            let dir = state.songs_dir.lock().unwrap().clone();
            let ids = dir.map(|d| scan_installed(&d)).unwrap_or_default();
            (
                200,
                "application/json; charset=utf-8",
                json!({ "ids": ids }).to_string().into_bytes(),
            )
        }
        _ => (404, "text/plain; charset=utf-8", b"not found".to_vec()),
    };
    finish(request, reply);
}

fn finish(request: tiny_http::Request, (status, ctype, body): Reply) {
    let response = Response::from_data(body)
        .with_status_code(status)
        .with_header(Header::from_bytes("Content-Type", ctype).expect("valid header"))
        .with_header(Header::from_bytes("Cache-Control", "no-store").expect("valid header"));
    let _ = request.respond(response);
}

fn scan_installed(songs_dir: &Path) -> Vec<String> {
    let mut db = nautica::load_installed_db(songs_dir);
    let mut dirty = false;
    // migrate legacy per-chart-folder meta files into the central DB, then delete them
    if let Ok(rd) = std::fs::read_dir(songs_dir) {
        for entry in rd.flatten() {
            let meta = entry.path().join("_ksm_loader_meta.json");
            if let Ok(text) = std::fs::read_to_string(&meta) {
                if let Ok(v) = serde_json::from_str::<Value>(&text) {
                    if let Some(id) = v.get("id").and_then(|i| i.as_str()) {
                        if !db.contains_key(id) {
                            db.insert(id.to_string(), v);
                        }
                    }
                }
                let _ = std::fs::remove_file(&meta);
                dirty = true;
            }
        }
    }
    if dirty {
        nautica::save_installed_db(songs_dir, &db);
    }
    db.keys().cloned().collect()
}

// ---------------------------------------------------------------- url utils

fn split_path_query(raw: &str) -> (String, String) {
    // split before decoding so an encoded '?' inside a query value survives
    match raw.split_once('?') {
        Some((p, q)) => (percent_decode(p), q.to_string()),
        None => (percent_decode(raw), String::new()),
    }
}

fn parse_query(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        map.insert(percent_decode(k), percent_decode(v));
    }
    map
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push((h * 16 + l) as u8);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
