// nautica.rs — ksm.dev (Nautica) client: search, download, extract into K-Shoot MANIA songs folder.
// API verified against https://ksm.dev and puddi/nautica-downloader:
//   GET https://ksm.dev/app/songs?q=<query>&page=<n>   -> { data: [Song], links.next, meta.total }
//   GET https://ksm.dev/app/songs/{id}                 -> { data: Song }
//   GET https://ksm.dev/app/songs/{id}/download        -> zip bytes (may use SJIS filenames)

use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};

const BASE: &str = "https://ksm.dev";

#[derive(Clone, Debug)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub uploader: String,
    pub uploaded_at: String,
    /// Direct CDN zip URL from the song detail JSON (may contain non-ASCII/spaces).
    pub cdn_download_url: Option<String>,
}

impl Song {
    fn from_json(v: &Value) -> Option<Song> {
        Some(Song {
            id: v.get("id")?.as_str()?.to_string(),
            title: v.get("title").and_then(|t| t.as_str()).unwrap_or("(untitled)").to_string(),
            artist: v.get("artist").and_then(|a| a.as_str()).unwrap_or("(unknown)").to_string(),
            uploader: v
                .get("user")
                .and_then(|u| u.get("name"))
                .and_then(|n| n.as_str())
                .unwrap_or("(unknown)")
                .to_string(),
            uploaded_at: v.get("uploaded_at").and_then(|t| t.as_str()).unwrap_or("").to_string(),
            cdn_download_url: v
                .get("cdn_download_url")
                .and_then(|u| u.as_str())
                .map(|s| s.to_string()),
        })
    }

    /// Folder name under the songs dir, puddi-cleanName style (Windows-safe).
    pub fn folder_name(&self) -> String {
        let raw = format!("[Nautica] {}", self.title);
        sanitize(&raw)
    }

    pub fn url(&self) -> String {
        format!("{}/app/songs/{}", BASE, self.id)
    }
}

pub fn sanitize(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            ':' | '"' | '?' | '<' | '>' | '|' | '*' | '/' | '\\' => out.push('-'),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    let trimmed = out.trim_end_matches(['.', ' ']);
    if trimmed.is_empty() { "-".to_string() } else { trimmed.to_string() }
}

fn http_get(url: &str) -> Result<ureq::Response, String> {
    ureq::get(url)
        .set("Accept", "application/json")
        .set("User-Agent", "ksm-loader/1.0 (KSM v2 song installer)")
        .timeout(std::time::Duration::from_secs(30))
        .call()
        .map_err(|e| format!("request to {} failed: {}", url, e))
}

fn response_json(resp: ureq::Response) -> Result<Value, String> {
    let text = resp
        .into_string()
        .map_err(|e| format!("failed to read response body: {}", e))?;
    serde_json::from_str(&text).map_err(|e| format!("bad JSON from ksm.dev: {}", e))
}

pub fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Search ksm.dev. Returns (songs, total_results).
pub fn search(query: &str, page: u32) -> Result<(Vec<Song>, u64), String> {
    let url = format!("{}/app/songs?q={}&page={}", BASE, percent_encode(query), page);
    let resp = http_get(&url)?;
    let body = response_json(resp)?;
    let data = body
        .get("data")
        .and_then(|d| d.as_array())
        .ok_or_else(|| "unexpected ksm.dev response (no data array)".to_string())?;
    let songs: Vec<Song> = data.iter().filter_map(Song::from_json).collect();
    let total = body
        .get("meta")
        .and_then(|m| m.get("total"))
        .and_then(|t| t.as_u64())
        .unwrap_or(0);
    Ok((songs, total))
}

/// Newest uploads, page N.
pub fn latest(page: u32) -> Result<(Vec<Song>, u64), String> {
    let url = format!("{}/app/songs?page={}", BASE, page);
    let resp = http_get(&url)?;
    let body = response_json(resp)?;
    let data = body
        .get("data")
        .and_then(|d| d.as_array())
        .ok_or_else(|| "unexpected ksm.dev response (no data array)".to_string())?;
    let songs: Vec<Song> = data.iter().filter_map(Song::from_json).collect();
    let total = body
        .get("meta")
        .and_then(|m| m.get("total"))
        .and_then(|t| t.as_u64())
        .unwrap_or(0);
    Ok((songs, total))
}

/// Raw ksm.dev API GET: returns the response body text unchanged (path+query
/// starting with '/'). Used by the web UI so the browser never needs CORS.
pub fn raw_api(path_and_query: &str) -> Result<String, String> {
    let resp = http_get(&format!("{}{}", BASE, path_and_query))?;
    let mut body = String::new();
    resp.into_reader()
        .read_to_string(&mut body)
        .map_err(|e| format!("read body: {}", e))?;
    Ok(body)
}

/// Fetch one song's metadata by id.
pub fn fetch_song(id: &str) -> Result<Song, String> {
    let url = format!("{}/app/songs/{}", BASE, id);
    let resp = http_get(&url)?;
    let body = response_json(resp)?;
    body.get("data")
        .and_then(Song::from_json)
        .ok_or_else(|| "unexpected ksm.dev song response".to_string())
}

/// Extract a ksm.dev song URL/id from user input. Accepts:
///   https://ksm.dev/app/songs/<uuid>  |  bare uuid  |  with query string
pub fn parse_song_id(input: &str) -> Option<String> {
    let input = input.trim();
    let part = if let Some(pos) = input.find("/app/songs/") {
        let rest = &input[pos + "/app/songs/".len()..];
        rest.split(['?', '/', '&']).next().unwrap_or(rest)
    } else if let Some(pos) = input.find("songs/") {
        let rest = &input[pos + "songs/".len()..];
        rest.split(['?', '/', '&']).next().unwrap_or(rest)
    } else {
        input
    };
    let part = part.trim();
    if part.len() == 36 && part.chars().filter(|c| *c == '-').count() == 4 {
        Some(part.to_string())
    } else {
        None
    }
}

/// Download the song zip with progress reporting (printed every 512 KiB).
/// Uses the CDN url from the song detail JSON; falls back to the legacy
/// /app/songs/{id}/download route. Validates the payload is really a zip (PK..).
pub fn download_zip(song: &Song) -> Result<Vec<u8>, String> {
    let url = match &song.cdn_download_url {
        Some(u) => encode_url_path(u),
        None => format!("{}/app/songs/{}/download", BASE, song.id),
    };
    let resp = ureq::get(&url)
        .set("User-Agent", "ksm-loader/1.0 (KSM v2 song installer)")
        .timeout(std::time::Duration::from_secs(300))
        .call()
        .map_err(|e| format!("download failed: {}", e))?;

    let is_html = resp.content_type().starts_with("text/html");
    let total = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<usize>().ok());
    let mut reader = resp.into_reader();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 65536];
    let mut last_report = 0usize;
    loop {
        let n = reader.read(&mut chunk).map_err(|e| format!("download read error: {}", e))?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() - last_report >= 512 * 1024 {
            match total {
                Some(t) => println!(
                    "    {} / {} ({:.0}%)",
                    fmt_bytes(buf.len()),
                    fmt_bytes(t),
                    100.0 * buf.len() as f64 / t.max(1) as f64
                ),
                None => println!("    {}", fmt_bytes(buf.len())),
            }
            last_report = buf.len();
        }
    }
    if buf.is_empty() {
        return Err("downloaded file is empty".to_string());
    }
    if is_html || &buf[..2.min(buf.len())] != b"PK" {
        return Err(
            "server did not return a zip (this song has no downloadable file)".to_string(),
        );
    }
    Ok(buf)
}

/// Percent-encode a URL's path segments (spaces, Japanese, etc.) while keeping '/'.
fn encode_url_path(url: &str) -> String {
    let Some(scheme_pos) = url.find("://") else {
        return url.to_string();
    };
    let after = scheme_pos + 3;
    let path_start = url[after..]
        .find('/')
        .map(|i| after + i)
        .unwrap_or(url.len());
    let (host_part, path) = url.split_at(path_start);
    let mut out = String::from(host_part);
    for seg in path.split('/') {
        if !seg.is_empty() {
            out.push('/');
            out.push_str(&percent_encode(seg));
        }
    }
    out
}

fn fmt_bytes(n: usize) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MiB", n as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.0} KiB", n as f64 / 1024.0)
    }
}

/// Decode a zip entry filename: UTF-8 when valid, otherwise Shift-JIS (classic KSM zips).
fn decode_name(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let (decoded, _, _) = encoding_rs::SHIFT_JIS.decode(raw);
            decoded.into_owned()
        }
    }
}

/// Safe join: reject absolute paths and `..` components (zip-slip).
fn safe_join(dest: &Path, rel: &str) -> Option<PathBuf> {
    let mut out = dest.to_path_buf();
    for comp in rel.split(['/', '\\']) {
        if comp.is_empty() || comp == "." {
            continue;
        }
        if comp == ".." {
            return None;
        }
        out.push(sanitize(comp));
    }
    Some(out)
}

/// Extract zip bytes into `dest`, creating it. Returns number of files written.
/// Single-root wrappers are flattened (e.g. every entry under `Song/…` or
/// `Song/Song/…` is lifted so the chart files sit directly in `dest`).
pub fn extract_zip_to(bytes: &[u8], dest: &Path) -> Result<usize, String> {
    let reader = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(reader).map_err(|e| format!("bad zip: {}", e))?;
    std::fs::create_dir_all(dest).map_err(|e| format!("cannot create {}: {}", dest.display(), e))?;

    // collect decoded entry paths first
    let mut entries: Vec<(usize, String)> = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| format!("zip entry {}: {}", i, e))?;
        entries.push((i, decode_name(entry.name_raw())));
    }

    // flatten while the root holds exactly one directory that contains everything
    for _ in 0..3 {
        let non_empty: Vec<&str> = entries
            .iter()
            .map(|(_, name)| name.as_str())
            .filter(|n| !n.is_empty())
            .collect();
        let firsts: Vec<&str> = non_empty
            .iter()
            .filter_map(|name| name.split(['/', '\\']).find(|c| !c.is_empty()))
            .collect();
        // every entry must be *inside* that single root dir (has a separator),
        // otherwise the root contains plain files -> stop flattening
        let all_nested = non_empty.iter().all(|n| n.contains('/') || n.contains('\\'));
        let root_dirs: std::collections::BTreeSet<&str> = firsts.iter().copied().collect();
        if root_dirs.len() != 1 || firsts.len() != non_empty.len() || !all_nested {
            break; // multiple roots, or root-level files exist -> stop flattening
        }
        let root = root_dirs.iter().next().unwrap();
        let prefix = format!("{}/", root);
        let prefix_bs = format!("{}\\", root);
        for (_, name) in entries.iter_mut() {
            if let Some(rest) = name.strip_prefix(&prefix) {
                *name = rest.to_string();
            } else if let Some(rest) = name.strip_prefix(&prefix_bs) {
                *name = rest.to_string();
            }
        }
    }

    let mut written = 0usize;
    for (i, name) in &entries {
        let mut entry = archive.by_index(*i).map_err(|e| format!("zip entry {}: {}", i, e))?;
        if entry.is_dir() {
            if let Some(p) = safe_join(dest, name) {
                std::fs::create_dir_all(&p).map_err(|e| format!("mkdir {}: {}", p.display(), e))?;
            }
            continue;
        }
        if name.is_empty() {
            continue;
        }
        let Some(target) = safe_join(dest, name) else {
            return Err(format!("unsafe zip entry rejected: {}", name));
        };
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("mkdir {}: {}", parent.display(), e))?;
        }
        let mut out = std::fs::File::create(&target)
            .map_err(|e| format!("create {}: {}", target.display(), e))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| format!("write {}: {}", target.display(), e))?;
        written += 1;
    }
    Ok(written)
}

/// Download + extract one song into the songs dir. Returns the destination folder.
/// Skips the download when the folder already contains a chart, unless force.
pub fn install_song(song: &Song, songs_dir: &Path, force: bool) -> Result<PathBuf, String> {
    let dest = songs_dir.join(song.folder_name());
    if !force {
        if dest.is_dir() {
            let has_chart = std::fs::read_dir(&dest)
                .map(|rd| {
                    rd.flatten()
                        .any(|e| {
                            e.path()
                                .extension()
                                .and_then(|x| x.to_str())
                                .map(|x| x.eq_ignore_ascii_case("ksh") || x.eq_ignore_ascii_case("kson"))
                                .unwrap_or(false)
                        })
                })
                .unwrap_or(false);
            if has_chart {
                return Ok(dest); // already installed
            }
        }
    }
    println!("  downloading \"{}\" — {} ({})", song.title, song.artist, song.uploader);
    let bytes = download_zip(song)?;
    let files = extract_zip_to(&bytes, &dest)?;
    // record the install in one central DB in the songs root; chart folders stay clean
    record_install(songs_dir, song, &dest);
    // remove a legacy per-folder meta file if this was a reinstall
    let _ = std::fs::remove_file(dest.join("_ksm_loader_meta.json"));
    println!("  installed {} file(s) -> {}", files, dest.display());
    Ok(dest)
}

/// Central install DB: `<songs>/_ksm_loader_installed.json` — one JSON object
/// mapping ksm.dev song id -> { title, artist, folder, source, ... }.
pub fn installed_db_path(songs_dir: &Path) -> PathBuf {
    songs_dir.join("_ksm_loader_installed.json")
}

pub fn load_installed_db(songs_dir: &Path) -> serde_json::Map<String, Value> {
    std::fs::read_to_string(installed_db_path(songs_dir))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

pub fn save_installed_db(songs_dir: &Path, db: &serde_json::Map<String, Value>) {
    let _ = std::fs::write(
        installed_db_path(songs_dir),
        serde_json::to_string_pretty(&Value::Object(db.clone())).unwrap_or_else(|_| "{}".into()),
    );
}

pub fn record_install(songs_dir: &Path, song: &Song, dest: &Path) {
    let mut db = load_installed_db(songs_dir);
    db.insert(
        song.id.clone(),
        serde_json::json!({
            "title": song.title,
            "artist": song.artist,
            "uploader": song.uploader,
            "uploaded_at": song.uploaded_at,
            "source": song.url(),
            "folder": dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            "installed_with": "ksm-loader",
        }),
    );
    save_installed_db(songs_dir, &db);
}
