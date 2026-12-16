// ksm-loader — single-exe K-Shoot MANIA chart loader + ksm.dev song installer.
// Chart loading ports USC (unnamed-sdvx-clone) Beatmap loader stack, extended for KSM v2 charts.
// Song installer talks to https://ksm.dev (Nautica) so charts go straight into the game folder.
//
// Usage:
//   ksm-loader                       — interactive: search ksm.dev, install into songs folder
//   ksm-loader <chart.ksh>           — convert one chart (writes <name>.json beside it)
//   ksm-loader <chart.ksh> -o x.json — choose the output path
//   ksm-loader <chart.ksh> --stdout  — print JSON to stdout instead of writing a file
//   ksm-loader --dir <folder>        — convert every .ksh in the folder (recursive)
//   ksm-loader --url <ksm.dev url> --dir <songs folder>   — install one song non-interactively

mod audio_effects;
mod beatmap_from_ksh;
mod kshootmap;
mod line_graph;
mod nautica;
mod objects;
mod output;
mod web;

use serde_json::json;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
ksm-loader — ksm.dev song installer + K-Shoot MANIA .ksh chart loader (USC port, KSM v2 spec)

Usage:
  ksm-loader                        Interactive mode: search ksm.dev, install songs
  ksm-loader --serve [PORT]         Web app: browse ksm.dev (jackets + previews),
                                    one-click install. --dir preselects songs folder.
  ksm-loader --url URL --dir DIR    Install one ksm.dev song (https://ksm.dev/app/songs/<id>)
  ksm-loader <chart.ksh>            Convert one chart -> <chart>.json next to it
  ksm-loader <chart.ksh> -o OUT     Write JSON to OUT ('-' = stdout)
  ksm-loader <chart.ksh> --stdout   Print JSON to stdout
  ksm-loader --dir <folder>         Convert every .ksh in the folder (recursive)
  ksm-loader --help                 Show this help
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--help" || a == "-h" || a == "/?") {
        print!("{}", HELP);
        return ExitCode::SUCCESS;
    }

    // ---- parse args ----
    let mut out_path: Option<PathBuf> = None;
    let mut stdout_mode = false;
    let mut dir_mode: Option<PathBuf> = None;
    let mut url_mode: Option<String> = None;
    let mut url_dir: Option<PathBuf> = None;
    let mut serve_mode = false;
    let mut serve_port: u16 = 8721;
    let mut inputs: Vec<PathBuf> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                i += 1;
                match args.get(i) {
                    Some(v) => {
                        if v == "-" {
                            stdout_mode = true;
                        } else {
                            out_path = Some(PathBuf::from(v));
                        }
                    }
                    None => {
                        eprintln!("error: -o requires a path");
                        return ExitCode::from(2);
                    }
                }
            }
            "--stdout" => stdout_mode = true,
            "--serve" => {
                serve_mode = true;
                // optional port right after --serve
                if let Some(next) = args.get(i + 1) {
                    if let Ok(p) = next.parse::<u16>() {
                        serve_port = p;
                        i += 1;
                    }
                }
            }
            "--dir" => {
                i += 1;
                match args.get(i) {
                    Some(v) => {
                        // used by both --dir batch convert and --url install target
                        if url_mode.is_some() {
                            url_dir = Some(PathBuf::from(v));
                        } else {
                            dir_mode = Some(PathBuf::from(v));
                        }
                    }
                    None => {
                        eprintln!("error: --dir requires a folder path");
                        return ExitCode::from(2);
                    }
                }
            }
            "--url" => {
                i += 1;
                match args.get(i) {
                    Some(v) => url_mode = Some(v.clone()),
                    None => {
                        eprintln!("error: --url requires a ksm.dev song URL");
                        return ExitCode::from(2);
                    }
                }
            }
            other => inputs.push(PathBuf::from(other)),
        }
        i += 1;
    }

    // ---- web app mode: browse ksm.dev, one-click install ----
    if serve_mode {
        // --dir before --serve would otherwise mean "batch convert"; here it
        // preselects the songs folder for the web app.
        let songs_dir = url_dir.clone().or(dir_mode.clone());
        return match web::serve(songs_dir, serve_port) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {}", e);
                ExitCode::from(1)
            }
        };
    }

    // ---- non-interactive: install one song from a ksm.dev URL ----
    if let Some(url) = url_mode {
        let Some(songs_dir) = url_dir else {
            eprintln!("error: --url needs --dir <songs folder>");
            return ExitCode::from(2);
        };
        return install_from_url(&url, &songs_dir);
    }

    // ---- no input? interactive menu ----
    if inputs.is_empty() && dir_mode.is_none() {
        return interactive_menu();
    }

    if inputs.len() > 1 {
        eprintln!("error: give exactly one chart file (or use --dir for batch)");
        return ExitCode::from(2);
    }
    run_single(&inputs[0], out_path.as_deref(), stdout_mode)
}

// =====================================================================
// Interactive ksm.dev installer
// =====================================================================

fn config_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("ksm-loader-config.json")
}

pub(crate) fn load_songs_dir() -> Option<PathBuf> {
    let text = std::fs::read_to_string(config_path()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let dir = PathBuf::from(v.get("songs_dir")?.as_str()?);
    if dir.is_dir() {
        Some(dir)
    } else {
        None
    }
}

pub(crate) fn save_songs_dir(dir: &Path) {
    let v = json!({ "songs_dir": dir.display().to_string() });
    let _ = std::fs::write(config_path(), serde_json::to_string_pretty(&v).unwrap_or_default());
}

fn ensure_songs_dir() -> Option<PathBuf> {
    if let Some(d) = load_songs_dir() {
        return Some(d);
    }
    println!("No songs folder configured yet.");
    println!("Choose your K-Shoot MANIA v2 \"songs\" folder — downloads are installed straight into it.");
    let picked = rfd::FileDialog::new()
        .set_title("Select your K-Shoot MANIA songs folder")
        .pick_folder();
    match picked {
        Some(p) if p.is_dir() => {
            save_songs_dir(&p);
            println!("Songs folder saved: {}", p.display());
            Some(p)
        }
        Some(p) => {
            println!("That folder doesn't exist: {}", p.display());
            None
        }
        None => {
            println!("No folder chosen.");
            None
        }
    }
}

fn interactive_menu() -> ExitCode {
    println!("ksm-loader — ksm.dev -> K-Shoot MANIA v2 installer");
    println!("===================================================");
    let Some(songs_dir) = ensure_songs_dir() else {
        return ExitCode::SUCCESS;
    };
    println!("Songs folder: {}", songs_dir.display());
    println!();

    loop {
        println!("1) Search ksm.dev        2) Browse newest uploads");
        println!("3) Install from URL      4) Change songs folder");
        println!("5) Convert .ksh/.kson    q) Quit");
        print!("> ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        match line.trim() {
            "1" => browse_flow(SearchMode::Query),
            "2" => browse_flow(SearchMode::Latest),
            "3" => url_flow(&songs_dir),
            "4" => match ensure_songs_dir_force() {
                Some(d) => println!("Songs folder: {}", d.display()),
                None => println!("Keeping previous folder."),
            },
            "5" => convert_flow(),
            "q" | "Q" | "" => break,
            other => {
                // bare URL paste is a shortcut for option 3
                if nautica::parse_song_id(other).is_some() {
                    let dir = load_songs_dir().unwrap_or(songs_dir.clone());
                    let _ = install_from_url(other, &dir);
                } else {
                    println!("Unknown option: {}", other);
                }
            }
        }
        println!();
    }
    ExitCode::SUCCESS
}

fn ensure_songs_dir_force() -> Option<PathBuf> {
    println!("Choose your K-Shoot MANIA v2 \"songs\" folder.");
    let picked = rfd::FileDialog::new()
        .set_title("Select your K-Shoot MANIA songs folder")
        .pick_folder();
    match picked {
        Some(p) if p.is_dir() => {
            save_songs_dir(&p);
            Some(p)
        }
        _ => None,
    }
}

enum SearchMode {
    Query,
    Latest,
}

/// Paginated result browser + multi-select downloader.
fn browse_flow(mode: SearchMode) {
    let Some(songs_dir) = load_songs_dir() else {
        println!("No songs folder configured. Use option 4 first.");
        return;
    };

    let query = match mode {
        SearchMode::Query => {
            print!("Search query (title/artist): ");
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            if std::io::stdin().read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            let q = line.trim().to_string();
            if q.is_empty() {
                println!("Empty query.");
                return;
            }
            q
        }
        SearchMode::Latest => String::new(),
    };

    let mut page: u32 = 1;
    let mut total: u64 = 0;
    let mut current: Vec<nautica::Song> = Vec::new();

    loop {
        print!("Loading page {}… ", page);
        let _ = std::io::stdout().flush();
        let result = if query.is_empty() {
            nautica::latest(page)
        } else {
            nautica::search(&query, page)
        };
        match result {
            Ok((songs, t)) => {
                total = t;
                current = songs;
            }
            Err(e) => {
                println!("failed: {}", e);
                return;
            }
        }
        println!();
        if current.is_empty() {
            println!("No results (page {}).", page);
            return;
        }
        println!("Results {}–{} of {} (page {}):", (page - 1) * 10 + 1, (page - 1) * 10 + current.len() as u32, total, page);
        for (idx, s) in current.iter().enumerate() {
            println!(
                "  {:>2}) {} — {}   [by {}, {}]",
                idx + 1,
                s.title,
                s.artist,
                s.uploader,
                &s.uploaded_at[..s.uploaded_at.len().min(10)]
            );
        }
        println!("Enter numbers to install (e.g. 1,3,5-8 or all) | n) next page  p) prev page  q) back");
        print!("> ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let cmd = line.trim();
        match cmd {
            "n" | "N" => {
                if (page as u64) * 10 < total {
                    page += 1;
                } else {
                    println!("Already on the last page.");
                }
            }
            "p" | "P" => {
                if page > 1 {
                    page -= 1;
                } else {
                    println!("Already on page 1.");
                }
            }
            "q" | "Q" | "" => return,
            sel => match parse_selection(sel, current.len()) {
                Ok(indices) => {
                    let mut installed = 0usize;
                    let mut skipped = 0usize;
                    let mut failed = 0usize;
                    for idx in indices {
                        let song = &current[idx];
                        match nautica::install_song(song, &songs_dir, false) {
                            Ok(_) => installed += 1,
                            Err(e) => {
                                // install_song returns Ok(dest) when skipped, so an Err is real
                                eprintln!("  error installing \"{}\": {}", song.title, e);
                                failed += 1;
                            }
                        }
                    }
                    let _ = skipped;
                    println!("Done. {} installed, {} failed.", installed, failed);
                    return;
                }
                Err(e) => {
                    println!("{}", e);
                }
            },
        }
    }
}

/// "1,3,5-8" or "all" -> zero-based indices.
fn parse_selection(s: &str, max: usize) -> Result<Vec<usize>, String> {
    let s = s.trim().to_ascii_lowercase();
    if s == "all" || s == "*" {
        return Ok((0..max).collect());
    }
    let mut out = Vec::new();
    for part in s.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((a, b)) = part.split_once('-') {
            let a: usize = a.trim().parse().map_err(|_| format!("not a number: {}", a.trim()))?;
            let b: usize = b.trim().parse().map_err(|_| format!("not a number: {}", b.trim()))?;
            if a == 0 || b < a || b > max {
                return Err(format!("range {}-{} out of bounds (1-{})", a, b, max));
            }
            out.extend(a - 1..=b - 1);
        } else {
            let n: usize = part.parse().map_err(|_| format!("not a number: {}", part))?;
            if n == 0 || n > max {
                return Err(format!("{} out of bounds (1-{})", n, max));
            }
            out.push(n - 1);
        }
    }
    out.sort_unstable();
    out.dedup();
    if out.is_empty() {
        return Err("nothing selected".to_string());
    }
    Ok(out)
}

fn url_flow(default_dir: &Path) {
    print!("ksm.dev song URL (https://ksm.dev/app/songs/…): ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let url = line.trim();
    let dir = load_songs_dir().unwrap_or_else(|| default_dir.to_path_buf());
    let code = install_from_url(url, &dir);
    let _ = code;
}

fn install_from_url(url: &str, songs_dir: &Path) -> ExitCode {
    let Some(id) = nautica::parse_song_id(url) else {
        eprintln!("error: could not find a song id in \"{}\"", url);
        return ExitCode::from(2);
    };
    if !songs_dir.is_dir() {
        eprintln!("error: songs folder does not exist: {}", songs_dir.display());
        return ExitCode::from(2);
    }
    match nautica::fetch_song(&id) {
        Ok(song) => match nautica::install_song(&song, songs_dir, false) {
            Ok(dest) => {
                println!("Ready: {}", dest.display());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {}", e);
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("error: {}", e);
            ExitCode::FAILURE
        }
    }
}

fn convert_flow() {
    println!("Choose a .ksh/.kson chart to convert to JSON…");
    let picked = rfd::FileDialog::new()
        .set_title("Choose a K-Shoot MANIA chart (.ksh / .kson)")
        .add_filter("K-Shoot MANIA charts", &["ksh", "kson"])
        .add_filter("All files", &["*"])
        .pick_file();
    match picked {
        Some(p) => {
            let _ = run_single(&p, None, false);
        }
        None => println!("No file chosen."),
    }
}

// =====================================================================
// Chart conversion (USC KShootMap port + KSM v2)
// =====================================================================

fn is_ksh(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("ksh")
    )
}

fn is_kson(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("kson")
    )
}

fn default_out_for(input: &Path) -> PathBuf {
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("chart");
    input.with_file_name(format!("{}.json", stem))
}

fn run_single(input: &Path, out_path: Option<&Path>, stdout_mode: bool) -> ExitCode {
    match convert_one(input) {
        Ok((value, summary)) => {
            println!("{}", summary);
            if stdout_mode {
                let text = serde_json::to_string_pretty(&value).unwrap_or_default();
                println!("{}", text);
                ExitCode::SUCCESS
            } else {
                let out = out_path.map(|p| p.to_path_buf()).unwrap_or_else(|| default_out_for(input));
                match write_json(&out, &value) {
                    Ok(()) => {
                        println!("JSON written to: {}", out.display());
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("error: failed to write {}: {}", out.display(), e);
                        ExitCode::FAILURE
                    }
                }
            }
        }
        Err(e) => {
            eprintln!("error: {}: {}", input.display(), e);
            ExitCode::FAILURE
        }
    }
}

fn run_batch(dir: &Path) -> ExitCode {
    if !dir.is_dir() {
        eprintln!("error: {} is not a folder", dir.display());
        return ExitCode::from(2);
    }
    let mut files = Vec::new();
    collect_ksh(dir, &mut files);
    files.sort();
    if files.is_empty() {
        println!("No .ksh files found under {}", dir.display());
        return ExitCode::SUCCESS;
    }
    let mut ok = 0usize;
    let mut failed = 0usize;
    for f in &files {
        match convert_one(f) {
            Ok((value, summary)) => {
                let out = default_out_for(f);
                match write_json(&out, &value) {
                    Ok(()) => {
                        ok += 1;
                        println!("[ok] {}", summary);
                        println!("     -> {}", out.display());
                    }
                    Err(e) => {
                        failed += 1;
                        eprintln!("[write-failed] {}: {}", f.display(), e);
                    }
                }
            }
            Err(e) => {
                failed += 1;
                eprintln!("[failed] {}: {}", f.display(), e);
            }
        }
    }
    println!("Done. {} converted, {} failed.", ok, failed);
    if failed > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn collect_ksh(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_ksh(&path, out);
        } else if is_ksh(&path) {
            out.push(path);
        }
    }
}

fn write_json(path: &Path, value: &serde_json::Value) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string());
    let mut file = std::fs::File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.write_all(b"\n")?;
    Ok(())
}

/// Load + convert one chart. Returns (JSON value, one-line summary).
fn convert_one(path: &Path) -> Result<(serde_json::Value, String), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read file: {}", e))?;

    // .kson (the v2 native JSON format): pass through embedded
    if is_kson(path) {
        let data: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| format!("invalid kson JSON: {}", e))?;
        let title = data
            .get("meta")
            .and_then(|m| m.get("title"))
            .and_then(|t| t.as_str())
            .unwrap_or("(untitled)")
            .to_string();
        let value = json!({
            "format": "ksm-loader/1",
            "source_file": path.display().to_string(),
            "chart": { "type": "kson", "note": "kson passed through embedded (native v2 JSON format)" },
            "data": data,
        });
        return Ok((value, format!("kson '{}' passed through", title)));
    }
    if !is_ksh(path) {
        return Err("not a .ksh or .kson file".to_string());
    }

    // ---- raw parse (USC KShootMap port) ----
    let (map, parse_issues) =
        kshootmap::KShootMap::parse(&bytes).map_err(|e| format!("ksh parse error: {}", e))?;

    // ---- object/graph conversion (USC BeatmapFromKSH port + v2) ----
    let mut warnings: Vec<String> = parse_issues
        .iter()
        .map(|w| format!("line {}: {}", w.line, w.message))
        .collect();
    let bd = beatmap_from_ksh::process_kshoot_map(&map, warnings)?;
    warnings = bd.warnings.clone();

    let value = output::build_output(path, &map, &bd);

    // ---- console summary ----
    let title = if bd.settings.title.is_empty() { "(untitled)" } else { &bd.settings.title };
    let is_v2 = value
        .get("chart")
        .and_then(|c| c.get("is_v2"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let stats = value.get("stats").cloned().unwrap_or(serde_json::json!({}));
    let summary = format!(
        "Loaded \"{}\" [{}{}-{}] — {} objects ({} buttons, {} holds, {} lasers, {} events), {} timing points, ~{} BPM{}",
        title,
        if is_v2 { "KSM v2" } else { "KSM v1" },
        if bd.ver.is_some() { ", ver " } else { "" },
        bd.ver.clone().unwrap_or_default(),
        stats.get("objects").and_then(|v| v.as_u64()).unwrap_or(0),
        {
            let b = stats.get("buttons").cloned().unwrap_or(serde_json::json!({}));
            let arr = b.as_array().cloned().unwrap_or_default();
            arr.iter().map(|v| v.as_u64().unwrap_or(0)).sum::<u64>()
        },
        {
            let h = stats.get("holds").cloned().unwrap_or(serde_json::json!({}));
            let arr = h.as_array().cloned().unwrap_or_default();
            arr.iter().map(|v| v.as_u64().unwrap_or(0)).sum::<u64>()
        },
        {
            let l = stats.get("lasers").cloned().unwrap_or(serde_json::json!({}));
            let arr = l.as_array().cloned().unwrap_or_default();
            arr.iter().map(|v| v.as_u64().unwrap_or(0)).sum::<u64>()
        },
        stats.get("events").and_then(|v| v.as_u64()).unwrap_or(0),
        stats.get("timing_points").and_then(|v| v.as_u64()).unwrap_or(0),
        stats
            .get("duration_ms")
            .and_then(|v| v.as_u64())
            .map(|ms| format!("{:.1} s / mode", ms as f64 / 1000.0))
            .unwrap_or_default(),
        if warnings.is_empty() {
            String::new()
        } else {
            format!(", {} warnings", warnings.len())
        }
    );

    for w in &warnings {
        eprintln!("  warning: {}", w);
    }

    Ok((value, summary))
}
