// Port of USC Beatmap KShootMap.cpp — raw .ksh text parsing into blocks/ticks/defines.
// Encoding handling follows USC + the official ksm-chart-format spec:
//   UTF-8 with BOM recommended; legacy charts may be Shift-JIS (ANSI/locale).

use crate::audio_effects::EffectTypeMap;

pub const SEPARATOR: &str = "--";

#[derive(Clone, Debug)]
pub struct KShootTickSetting {
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, Default)]
pub struct KShootTick {
    pub settings: Vec<KShootTickSetting>,
    /// original data for this tick
    pub buttons: String,
    pub fx: String,
    pub laser: String,
    pub add: String,
}

#[derive(Clone, Debug, Default)]
pub struct KShootBlock {
    pub ticks: Vec<KShootTick>,
}

#[derive(Clone, Debug, Default)]
pub struct KShootEffectDefinition {
    pub type_name: String,
    pub parameters: Vec<(String, String)>,
}

/// One graph point of a `#define_cam` camera pattern (v2)
#[derive(Clone, Debug)]
pub struct CamGraphPoint {
    pub position: i64, // 192 per measure
    pub value: f64,
    pub curve: Option<(f64, f64)>,
}

#[derive(Clone, Debug, Default)]
pub struct KShootCamDefinition {
    pub name: String,
    /// zoom_top / zoom_bottom / zoom_side / rotation_deg / rotation_deg_highway /
    /// rotation_deg_jdgline / rotation_deg_layer / center_split / highway_wipe
    pub graphs: Vec<(String, Vec<CamGraphPoint>)>,
    pub slam_shake: i32,          // default 1
    pub flip_by_direction: i32,   // default 1
}

#[derive(Debug)]
pub struct KShootMap {
    /// insertion-ordered settings (duplicates overwrite, like USC Map::FindOrAdd)
    pub settings: Vec<(String, String)>,
    pub blocks: Vec<KShootBlock>,
    pub fx_defines: Vec<(String, KShootEffectDefinition)>,
    pub filter_defines: Vec<(String, KShootEffectDefinition)>,
    /// v2: user-defined camera patterns
    pub cam_defines: Vec<(String, KShootCamDefinition)>,
    pub encoding: &'static str,
}

pub struct ParseIssue {
    pub line: usize,
    pub message: String,
}

impl KShootMap {
    pub fn setting(&self, key: &str) -> Option<&String> {
        self.settings.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// Parse from raw bytes. Returns the map, warnings and a fatal error (if any).
    pub fn parse(bytes: &[u8]) -> Result<(KShootMap, Vec<ParseIssue>), String> {
        let (text, encoding, bom_line_offset) = decode_bytes(bytes);

        let mut map = KShootMap {
            settings: Vec::new(),
            blocks: Vec::new(),
            fx_defines: Vec::new(),
            filter_defines: Vec::new(),
            cam_defines: Vec::new(),
            encoding,
        };
        let mut warnings: Vec<ParseIssue> = Vec::new();
        let mut line_number: usize = bom_line_offset;

        let lines = split_lines(&text);
        let mut it = lines.into_iter();

        // ---------- header ----------
        loop {
            let line = match it.next() {
                Some(l) => l,
                None => {
                    return Err(format!(
                        "Unexpected end of file in header (no \"{}\" bar line found)", SEPARATOR
                    ))
                }
            };
            line_number += 1;
            let line = line.trim();
            if line == SEPARATOR {
                break;
            }
            if line.is_empty() || line.starts_with("//") {
                continue;
            }
            match line.split_once('=') {
                Some((k, v)) => upsert(&mut map.settings, k.to_string(), v.to_string()),
                None => {
                    // USC: return false (fatal). Keep the failure descriptive.
                    return Err(format!("Invalid header line @{}: \"{}\"", line_number, line));
                }
            }
        }

        // ---------- body ----------
        let mut block = KShootBlock::default();
        let mut saw_any_bar = true; // header separator counted
        let mut ticks_since_bar = 0usize;
        while let Some(raw) = it.next() {
            line_number += 1;
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            if line == SEPARATOR {
                // USC keeps the pending tick (accumulated settings) across bar lines —
                // settings placed just after a bar line attach to the next block's first chart line.
                let mut pending: Option<KShootTick> = None;
                if let Some(last) = block.ticks.last() {
                    if last.buttons.is_empty() {
                        pending = block.ticks.pop();
                    }
                }
                map.blocks.push(std::mem::take(&mut block));
                saw_any_bar = true;
                ticks_since_bar = 0;
                if let Some(p) = pending {
                    block.ticks.push(p);
                }
                continue;
            }
            if line.starts_with("//") || line.starts_with(';') {
                continue; // comment lines (';' comments are unofficial but ignored, as USC does)
            }
            if let Some(rest) = line.strip_prefix('#') {
                // definition line: #define_<type> <name> <value>
                let tokens: Vec<&str> = rest.split_whitespace().collect();
                if tokens.len() != 3 {
                    warnings.push(ParseIssue {
                        line: line_number,
                        message: format!("Invalid define found in ksh file: \"{}\"", line),
                    });
                    continue;
                }
                let def_type = tokens[0];
                let def_name = tokens[1].to_string();
                let params_raw = tokens[2];

                let mut def = KShootEffectDefinition { type_name: def_name.clone(), parameters: Vec::new() };
                let mut bad_param = false;
                for param in params_raw.split(';') {
                    match param.split_once('=') {
                        Some((k, v)) => def.parameters.push((k.to_string(), v.to_string())),
                        None => {
                            warnings.push(ParseIssue {
                                line: line_number,
                                message: format!(
                                    "Invalid parameter in custom effect definition for [{}]@{}: \"{}\"",
                                    def_name, line_number, param
                                ),
                            });
                            bad_param = true;
                        }
                    }
                }
                let _ = bad_param;
                match def_type {
                    "#define_fx" => upsert_def(&mut map.fx_defines, def_name, def),
                    "#define_filter" => upsert_def(&mut map.filter_defines, def_name, def),
                    "#define_cam" => {
                        match parse_cam_definition(&tokens[1], params_raw) {
                            Ok(cam) => {
                                // validate first point position == 0 (spec)
                                for (pname, pts) in &cam.graphs {
                                    if let Some(first) = pts.first() {
                                        if first.position != 0 {
                                            warnings.push(ParseIssue {
                                                line: line_number,
                                                message: format!(
                                                    "Camera pattern \"{}\" ({}): first graph point position must be 0",
                                                    cam.name, pname
                                                ),
                                            });
                                        }
                                    }
                                }
                                upsert_cam(&mut map.cam_defines, cam.name.clone(), cam);
                            }
                            Err(e) => warnings.push(ParseIssue {
                                line: line_number,
                                message: format!("Invalid #define_cam: {}", e),
                            }),
                        }
                    }
                    _ => warnings.push(ParseIssue {
                        line: line_number,
                        message: format!("Unknown define statement in ksh @{}: \"{}\"", line_number, line),
                    }),
                }
                continue;
            }
            match line.split_once('=') {
                Some((k, v)) => {
                    // tick setting: belongs to the *next* chart line of this block
                    // (USC accumulates into the pending tick until a chart line arrives)
                    match block.ticks.last_mut() {
                        Some(t) if t.buttons.is_empty() => {
                            t.settings.push(KShootTickSetting { key: k.to_string(), value: v.to_string() });
                        }
                        _ => {
                            block.ticks.push(KShootTick {
                                settings: vec![KShootTickSetting { key: k.to_string(), value: v.to_string() }],
                                ..Default::default()
                            });
                        }
                    }
                }
                None => {
                    // chart line: buttons|fx|laser(+add) — USC KShootMap.cpp splits at the
                    // first two '|' only; laser = everything after the second '|' (may
                    // itself contain '|' in legacy 5-field lines, which USC reads as
                    // laser="0|" add="00|00" style garbage — we keep the same tolerance:
                    // buttons must be 4 chars, fx exactly 2, laser >= 2 (all fatal).
                    let mut parts = line.splitn(3, '|');
                    let buttons = parts.next().unwrap_or("").to_string();
                    let fx = parts.next().unwrap_or("").to_string();
                    let laser_full = parts.next().unwrap_or("").to_string();

                    if buttons.chars().count() != 4 {
                        return Err(format!("Invalid buttons at line {}", line_number));
                    }
                    if fx.chars().count() != 2 {
                        return Err(format!("Invalid FX buttons at line {}", line_number));
                    }
                    if laser_full.chars().count() < 2 {
                        return Err(format!("Invalid lasers at line {}", line_number));
                    }
                    let (laser, add) = if laser_full.chars().count() > 2 {
                        let add: String = laser_full.chars().skip(2).collect();
                        let laser: String = laser_full.chars().take(2).collect();
                        (laser, add)
                    } else {
                        (laser_full, String::new())
                    };

                    // attach to pending tick (settings from preceding option lines belong to this tick)
                    match block.ticks.last_mut() {
                        Some(t) if t.buttons.is_empty() && t.fx.is_empty() => {
                            t.buttons = buttons;
                            t.fx = fx;
                            t.laser = laser;
                            t.add = add;
                        }
                        _ => {
                            block.ticks.push(KShootTick { buttons, fx, laser, add, settings: Vec::new() });
                        }
                    }
                    ticks_since_bar += 1;
                }
            }
        }
        // spec: the last bar line is required after all chart lines
        if !block.ticks.is_empty() {
            // drop trailing pending (settings-only) tick — no chart line consumed it
            if let Some(last) = block.ticks.last() {
                if last.buttons.is_empty() {
                    block.ticks.pop();
                    warnings.push(ParseIssue {
                        line: line_number,
                        message: "Trailing tick-setting(s) after the last chart line were dropped".to_string(),
                    });
                }
            }
            if !block.ticks.is_empty() {
                map.blocks.push(block);
                warnings.push(ParseIssue {
                    line: line_number,
                    message: "Missing final bar line (\"--\") after the last chart line — block appended anyway".to_string(),
                });
            }
        }
        if map.blocks.is_empty() {
            return Err("No chart blocks found in file".to_string());
        }

        Ok((map, warnings))
    }

    /// USC KShootMap::TranslateLaserChar — 51 positions 0..50 mapped to 0.0..1.0
    pub fn translate_laser_char(c: char) -> Option<f32> {
        let idx = laser_char_index(c)?;
        Some(idx as f32 / 50.0)
    }
}

pub fn laser_char_index(c: char) -> Option<u32> {
    // '0'..'9' (10), 'A'..'Z' (26), 'a'..'o' (15) = 51 steps
    let mut idx = 0u32;
    for range in [('0', '9'), ('A', 'Z'), ('a', 'o')] {
        let (s, e) = (range.0 as u32, range.1 as u32);
        let cv = c as u32;
        if cv >= s && cv <= e {
            return Some(idx + (cv - s));
        }
        idx += e - s + 1;
    }
    None
}

fn upsert(map: &mut Vec<(String, String)>, k: String, v: String) {
    if let Some(entry) = map.iter_mut().find(|(ek, _)| *ek == k) {
        entry.1 = v;
    } else {
        map.push((k, v));
    }
}

fn upsert_def(map: &mut Vec<(String, KShootEffectDefinition)>, k: String, v: KShootEffectDefinition) {
    if let Some(entry) = map.iter_mut().find(|(ek, _)| *ek == k) {
        entry.1 = v;
    } else {
        map.push((k, v));
    }
}

fn upsert_cam(map: &mut Vec<(String, KShootCamDefinition)>, k: String, v: KShootCamDefinition) {
    if let Some(entry) = map.iter_mut().find(|(ek, _)| *ek == k) {
        entry.1 = v;
    } else {
        map.push((k, v));
    }
}

fn parse_cam_definition(name: &str, params_raw: &str) -> Result<KShootCamDefinition, String> {
    let mut cam = KShootCamDefinition { name: name.to_string(), ..Default::default() };
    cam.slam_shake = 1;
    cam.flip_by_direction = 1;

    const CAM_PARAMS: [&str; 9] = [
        "zoom_top", "zoom_bottom", "zoom_side", "rotation_deg", "rotation_deg_highway",
        "rotation_deg_jdgline", "rotation_deg_layer", "center_split", "highway_wipe",
    ];

    for param in params_raw.split(';') {
        let (k, v) = param
            .split_once('=')
            .ok_or_else(|| format!("camera parameter \"{}\" missing '='", param))?;
        if k == "slam_shake" {
            cam.slam_shake = parse_i64(v).unwrap_or(1) as i32;
        } else if k == "flip_by_direction" {
            cam.flip_by_direction = parse_i64(v).unwrap_or(1) as i32;
        } else if CAM_PARAMS.contains(&k) {
            let mut points = Vec::new();
            for gp in v.split(',') {
                let parts: Vec<&str> = gp.split(':').collect();
                if parts.len() < 2 {
                    return Err(format!("bad graph point \"{}\" in \"{}\"", gp, k));
                }
                let position = parse_i64(parts[0])
                    .ok_or_else(|| format!("bad position in graph point \"{}\"", gp))?;
                let value = parse_f64(parts[1])
                    .ok_or_else(|| format!("bad value in graph point \"{}\"", gp))?;
                let curve = if parts.len() >= 4 {
                    Some((
                        parse_f64(parts[2]).unwrap_or(0.0),
                        parse_f64(parts[3]).unwrap_or(0.0),
                    ))
                } else {
                    None
                };
                points.push(CamGraphPoint { position, value, curve });
            }
            cam.graphs.push((k.to_string(), points));
        } else {
            return Err(format!("unknown camera parameter \"{}\"", k));
        }
    }
    Ok(cam)
}

/// decode with BOM detection; falls back to Shift-JIS for legacy charts
fn decode_bytes(bytes: &[u8]) -> (String, &'static str, usize) {
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        let text = String::from_utf8_lossy(&bytes[3..]).into_owned();
        return (text, "UTF-8 (BOM)", 0);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return (text.to_string(), "UTF-8 (no BOM)", 0);
    }
    // legacy: Shift-JIS (ANSI charts, typically Japanese locale)
    let (cow, _, had_errors) = encoding_rs::SHIFT_JIS.decode(bytes);
    let text = cow.into_owned();
    let note = if had_errors { "Shift-JIS (with replacement chars)" } else { "Shift-JIS" };
    (text, note, 0)
}

fn split_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push(std::mem::take(&mut current));
        } else if c == '\n' {
            out.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

// ---- C runtime style numeric parsing (atol/atof/sscanf %i semantics) --------------

pub fn parse_i64(s: &str) -> Option<i64> {
    let t = s.trim_start();
    let mut chars = t.chars().peekable();
    let mut sign = 1i64;
    if let Some(&c) = chars.peek() {
        if c == '+' || c == '-' {
            if c == '-' {
                sign = -1;
            }
            chars.next();
        }
    }
    let mut digits = String::new();
    for c in chars.by_ref() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            break;
        }
    }
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i64>().ok().map(|v| sign * v)
}

pub fn parse_f64(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let mut chars = t.chars().peekable();
    let mut sign = 1.0f64;
    if let Some(&c) = chars.peek() {
        if c == '+' || c == '-' {
            if c == '-' {
                sign = -1.0;
            }
            chars.next();
        }
    }
    let mut mantissa = String::new();
    let mut seen_dot = false;
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            mantissa.push(c);
            chars.next();
        } else if c == '.' && !seen_dot {
            seen_dot = true;
            mantissa.push(c);
            chars.next();
        } else {
            break;
        }
    }
    // optional exponent
    if let Some(&c) = chars.peek() {
        if c == 'e' || c == 'E' {
            let save = mantissa.clone();
            mantissa.push(c);
            chars.next();
            if let Some(&sc) = chars.peek() {
                if sc == '+' || sc == '-' {
                    mantissa.push(sc);
                    chars.next();
                }
            }
            let mut exp = String::new();
            while let Some(&dc) = chars.peek() {
                if dc.is_ascii_digit() {
                    exp.push(dc);
                    chars.next();
                } else {
                    break;
                }
            }
            if exp.is_empty() {
                mantissa = save; // no exponent digits: rewind
            } else {
                mantissa.push_str(&exp);
            }
        }
    }
    if mantissa.is_empty() || mantissa == "." {
        return None;
    }
    mantissa.parse::<f64>().ok().map(|v| sign * v)
}

/// C atol: leading int, 0 on failure
pub fn c_atol(s: &str) -> i64 {
    parse_i64(s).unwrap_or(0)
}

/// C atof: leading float, 0.0 on failure
pub fn c_atof(s: &str) -> f64 {
    parse_f64(s).unwrap_or(0.0)
}

/// quick encoding sniff used by main to decide ksh vs kson
pub fn looks_like_kson(bytes: &[u8]) -> bool {
    let t = String::from_utf8_lossy(bytes);
    let t = t.trim_start();
    t.starts_with('{') && t.contains("\"meta\"") || (t.starts_with('{') && t.contains("\"version\"") && t.contains("\"notes\""))
}

#[allow(dead_code)]
pub fn unused_effectmap_guard(_: &EffectTypeMap) {}
