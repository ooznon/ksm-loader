// JSON dump of the parsed chart (the "convert" output of the tool).

use serde_json::{json, Map, Value};
use std::path::Path;

use crate::audio_effects::*;
use crate::beatmap_from_ksh::{BeatmapData, CustomEffectEntry};
use crate::kshootmap::{KShootCamDefinition, KShootMap};
use crate::line_graph::LineGraph;
use crate::objects::*;

pub fn effect_type_name(id: u16) -> String {
    match builtin_effect_name(id) {
        Some(n) => n.to_string(),
        None => {
            if id >= EFFECT_USER_DEFINED0 {
                format!("user{}", id - EFFECT_USER_DEFINED0)
            } else {
                format!("unknown({})", id)
            }
        }
    }
}

fn ease_name(e: EaseKind) -> &'static str {
    match e {
        EaseKind::Linear => "linear",
        EaseKind::EaseInExpo => "ease_in_expo",
        EaseKind::EaseOutCubic => "ease_out_cubic",
    }
}

fn param_f(p: &EffectParam<f32>) -> Value {
    if p.is_range {
        json!({ "start": p.values[0], "end": p.values[1], "easing": ease_name(p.ease) })
    } else {
        json!(p.values[0])
    }
}

fn param_i(p: &EffectParam<i32>) -> Value {
    if p.is_range {
        json!({ "start": p.values[0], "end": p.values[1], "easing": ease_name(p.ease) })
    } else {
        json!(p.values[0])
    }
}

fn duration_json(d: &DurationVal) -> Value {
    match d {
        DurationVal::Rate(r) => json!({ "rate": r }),
        DurationVal::Time(ms) => json!({ "ms": ms }),
    }
}

fn param_dur(p: &EffectParam<DurationVal>) -> Value {
    if p.is_range {
        json!({ "start": duration_json(&p.values[0]), "end": duration_json(&p.values[1]), "easing": ease_name(p.ease) })
    } else {
        duration_json(&p.values[0])
    }
}

fn effect_to_json(e: &AudioEffect) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!(effect_type_name(e.effect_type)));
    m.insert("duration".into(), param_dur(&e.duration));
    m.insert("mix".into(), param_f(&e.mix));
    macro_rules! add_f {
        ($k:expr, $v:expr) => {
            if let Some(p) = $v {
                m.insert($k.to_string(), param_f(p));
            }
        };
    }
    macro_rules! add_i {
        ($k:expr, $v:expr) => {
            if let Some(p) = $v {
                m.insert($k.to_string(), param_i(p));
            }
        };
    }
    macro_rules! add_d {
        ($k:expr, $v:expr) => {
            if let Some(p) = $v {
                m.insert($k.to_string(), param_dur(p));
            }
        };
    }
    add_f!("retrigger_gate", &e.retrigger_gate);
    add_d!("retrigger_reset", &e.retrigger_reset);
    add_f!("gate_gate", &e.gate_gate);
    add_i!("flanger_offset", &e.flanger_offset);
    add_i!("flanger_depth", &e.flanger_depth);
    add_f!("flanger_feedback", &e.flanger_feedback);
    add_f!("flanger_stereo_width", &e.flanger_stereo_width);
    add_f!("flanger_volume", &e.flanger_volume);
    add_i!("phaser_stage", &e.phaser_stage);
    add_f!("phaser_min", &e.phaser_min);
    add_f!("phaser_max", &e.phaser_max);
    add_f!("phaser_q", &e.phaser_q);
    add_f!("phaser_feedback", &e.phaser_feedback);
    add_f!("phaser_stereo_width", &e.phaser_stereo_width);
    add_f!("phaser_hi_cut_gain", &e.phaser_hi_cut_gain);
    add_i!("bitcrusher_reduction", &e.bitcrusher_reduction);
    add_f!("wobble_max", &e.wobble_max);
    add_f!("wobble_min", &e.wobble_min);
    add_f!("wobble_q", &e.wobble_q);
    add_d!("sidechain_attack", &e.sidechain_attack);
    add_d!("sidechain_hold", &e.sidechain_hold);
    add_d!("sidechain_release", &e.sidechain_release);
    add_f!("sidechain_ratio", &e.sidechain_ratio);
    add_f!("echo_feedback", &e.echo_feedback);
    add_f!("panning", &e.panning_panning);
    add_f!("pitchshift_amount", &e.pitchshift_amount);
    add_f!("lpf_q", &e.lpf_q);
    add_f!("lpf_freq", &e.lpf_freq);
    add_f!("hpf_q", &e.hpf_q);
    add_f!("hpf_freq", &e.hpf_freq);
    add_f!("peaking_gain", &e.peaking_gain);
    add_f!("peaking_q", &e.peaking_q);
    add_f!("peaking_freq", &e.peaking_freq);
    add_i!("switchaudio_index", &e.switchaudio_index);
    Value::Object(m)
}

fn custom_effect_to_json(e: &CustomEffectEntry) -> Value {
    json!({
        "type_id": e.type_id,
        "type": effect_type_name(e.type_id),
        "name": e.name,
        "effect": effect_to_json(&e.effect),
    })
}

fn roll_name(r: TrackRollBehaviour) -> String {
    if r.contains(TrackRollBehaviour::MANUAL) {
        return "manual".to_string();
    }
    let level = if r.contains(TrackRollBehaviour::BIGGEST) {
        "biggest"
    } else if r.contains(TrackRollBehaviour::BIGGER) {
        "bigger"
    } else if r.contains(TrackRollBehaviour::NORMAL) {
        "normal"
    } else {
        "zero"
    };
    if r.contains(TrackRollBehaviour::KEEP) {
        format!("keep_{}", level)
    } else {
        level.to_string()
    }
}

fn graph_to_json(g: &LineGraph) -> Value {
    let pts: Vec<Value> = g
        .iter()
        .map(|(t, p)| {
            let mut m = Map::new();
            m.insert("time".into(), json!(t));
            if p.is_slam() {
                m.insert("value".into(), json!([p.value.0, p.value.1]));
                m.insert("slam".into(), json!(true));
            } else {
                m.insert("value".into(), json!(p.value.0));
            }
            if p.curve != (0.0, 0.0) {
                m.insert("curve".into(), json!([p.curve.0, p.curve.1]));
            }
            Value::Object(m)
        })
        .collect();
    json!(pts)
}

fn spin_to_json(s: &SpinStruct) -> Value {
    if s.spin_type == SpinType::None {
        return Value::Null;
    }
    let type_name = match s.spin_type {
        SpinType::Full => "full",
        SpinType::Quarter => "half",
        SpinType::Bounce => "swing",
        SpinType::None => unreachable!(),
    };
    let mut m = Map::new();
    m.insert("type".into(), json!(type_name));
    m.insert("direction".into(), json!(s.direction));
    m.insert("duration".into(), json!(s.duration));
    if s.spin_type == SpinType::Bounce {
        m.insert("scale".into(), json!(s.amplitude));
        m.insert("repetitions".into(), json!(s.frequency));
        m.insert("decay".into(), json!(s.decay));
    }
    if let Some(rot) = s.rotations {
        m.insert("rotations".into(), json!(rot));
    }
    if let Some(deg) = s.max_degree {
        m.insert("max_degree".into(), json!(deg));
    }
    Value::Object(m)
}

fn object_to_json(id: usize, obj: &ObjectState, links: &(Option<u32>, Option<u32>)) -> Value {
    let mut m = Map::new();
    m.insert("id".into(), json!(id));
    match obj {
        ObjectState::Button(o) => {
            m.insert("type".into(), json!("button"));
            m.insert("time".into(), json!(o.time));
            m.insert("index".into(), json!(o.index));
            m.insert("block".into(), json!(o.block));
            m.insert("tick_in_block".into(), json!(o.tick_in_block));
            if o.has_sample {
                m.insert("sample_index".into(), json!(o.sample_index));
                m.insert("sample_volume".into(), json!(o.sample_volume));
            }
        }
        ObjectState::Hold(o) => {
            m.insert("type".into(), json!("hold"));
            m.insert("time".into(), json!(o.time));
            m.insert("duration".into(), json!(o.duration));
            m.insert("index".into(), json!(o.index));
            m.insert("block".into(), json!(o.block));
            m.insert("tick_in_block".into(), json!(o.tick_in_block));
            m.insert(
                "effect".into(),
                json!({
                    "type": effect_type_name(o.effect_type),
                    "params": [o.effect_params[0], o.effect_params[1]],
                }),
            );
            if let Some(p) = links.0 {
                m.insert("prev".into(), json!(p));
            }
            if let Some(n) = links.1 {
                m.insert("next".into(), json!(n));
            }
        }
        ObjectState::Laser(o) => {
            m.insert("type".into(), json!("laser"));
            m.insert("time".into(), json!(o.time));
            m.insert("duration".into(), json!(o.duration));
            m.insert("index".into(), json!(o.index)); // 0 = L, 1 = R
            m.insert("points".into(), json!([o.points[0], o.points[1]]));
            m.insert("tick".into(), json!(o.tick));
            m.insert("block".into(), json!(o.block));
            m.insert("tick_in_block".into(), json!(o.tick_in_block));
            if o.flags & laser_flags::INSTANT != 0 {
                m.insert("slam".into(), json!(true));
            }
            if o.flags & laser_flags::EXTENDED != 0 {
                m.insert("extended".into(), json!(true));
            }
            let spin = spin_to_json(&o.spin);
            if !spin.is_null() {
                m.insert("spin".into(), spin);
            }
            if let Some(p) = links.0 {
                m.insert("prev".into(), json!(p));
            }
            if let Some(n) = links.1 {
                m.insert("next".into(), json!(n));
            }
        }
        ObjectState::Event(o) => {
            m.insert("type".into(), json!("event"));
            m.insert("time".into(), json!(o.time));
            let key_name = match o.key {
                EventKey::SlamVolume => "slam_volume",
                EventKey::LaserEffectType => "laser_effect_type",
                EventKey::LaserEffectMix => "laser_effect_mix",
                EventKey::TrackRollBehaviour => "track_roll_behaviour",
                EventKey::ChartEnd => "chart_end",
                EventKey::LaserSlamSound => "laser_slam_sound",
                EventKey::CameraPattern => "camera_pattern",
                EventKey::LaserCurve => "laser_curve",
            };
            m.insert("key".into(), json!(key_name));
            if !o.source_param.is_empty() {
                m.insert("source".into(), json!(o.source_param));
            }
            m.insert("inter_tick_index".into(), json!(o.inter_tick_index));
            m.insert(
                "value".into(),
                match &o.value {
                    EventValue::Float(f) => json!(f),
                    EventValue::Effect(t) => json!(effect_type_name(*t)),
                    EventValue::Roll(r) => json!(roll_name(*r)),
                    EventValue::ChartEnd => json!(null),
                    EventValue::SlamSound(s) => json!(s),
                    EventValue::Camera { name, length, scale, direction } => json!({
                        "pattern": name,
                        "length": length,
                        "scale": scale,
                        "direction": direction,
                    }),
                    EventValue::Curve { lane, a, b } => json!({
                        "lane": if *lane == 0 { "L" } else { "R" },
                        "a": a,
                        "b": b,
                    }),
                },
            );
        }
    }
    Value::Object(m)
}

fn cam_to_json(c: &KShootCamDefinition) -> Value {
    json!({
        "name": c.name,
        "slam_shake": c.slam_shake,
        "flip_by_direction": c.flip_by_direction,
        "graphs": c
            .graphs
            .iter()
            .map(|(name, pts)| {
                json!({
                    "graph": name,
                    "points": pts.iter().map(|p| {
                        let mut m = Map::new();
                        m.insert("position".into(), json!(p.position));
                        m.insert("value".into(), json!(p.value));
                        if let Some((a, b)) = p.curve {
                            m.insert("curve".into(), json!([a, b]));
                        }
                        Value::Object(m)
                    }).collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>(),
    })
}

/// Port of Beatmap::GetModeBPM (returns BPM × 100, rounded, USC semantics).
pub fn mode_bpm_x100(points: &[TimingPoint], end_time: MapTime) -> i32 {
    let mut bpm_to_duration: std::collections::BTreeMap<i32, i32> = std::collections::BTreeMap::new();
    let mut last_time: MapTime = 0;
    for tp in points {
        let duration = tp.time - last_time;
        last_time = tp.time;
        *bpm_to_duration.entry((6000000.0 / tp.beat_duration).round() as i32).or_insert(0) += duration.max(0);
    }
    if let Some(last_tp) = points.last() {
        let duration = end_time - last_tp.time;
        *bpm_to_duration
            .entry((6000000.0 / last_tp.beat_duration).round() as i32)
            .or_insert(0) += duration.max(0);
    }
    let mut max_duration = 0;
    let mut max_bpm = 0;
    for (&bpm, &duration) in &bpm_to_duration {
        if duration > max_duration {
            max_duration = duration;
            max_bpm = bpm;
        }
    }
    max_bpm
}

fn difficulty_name(d: u8) -> &'static str {
    match d {
        1 => "challenge",
        2 => "extended",
        3 => "infinite",
        _ => "light",
    }
}

fn asset_entry(chart_dir: &Path, rel: &str) -> Value {
    if rel.is_empty() {
        return json!({ "path": "", "exists": false, "missing": false });
    }
    let full = chart_dir.join(rel);
    let exists = std::fs::metadata(&full).is_ok();
    json!({ "path": rel, "exists": exists, "missing": !exists })
}

fn assets_to_json(chart_dir: &Path, s: &crate::beatmap_from_ksh::ParsedSettings, bd: &BeatmapData) -> Value {
    let mut m = Map::new();
    m.insert("jacket".into(), asset_entry(chart_dir, &s.jacket_path));
    m.insert("background".into(), asset_entry(chart_dir, &s.background_path));
    m.insert("foreground".into(), asset_entry(chart_dir, &s.foreground_path));
    m.insert("audio_no_fx".into(), asset_entry(chart_dir, &s.audio_no_fx));
    if let Some(fx) = &s.audio_fx {
        m.insert("audio_fx".into(), asset_entry(chart_dir, fx));
    }
    if let Some(l) = &s.audio_laser {
        m.insert("audio_laser".into(), asset_entry(chart_dir, l));
    }
    if let Some(b) = &s.audio_both {
        m.insert("audio_both".into(), asset_entry(chart_dir, b));
    }
    for (i, p) in bd.sample_paths.iter().enumerate() {
        m.insert(format!("sample_{}", i), asset_entry(chart_dir, p));
    }
    for (i, p) in bd.switchable_paths.iter().enumerate() {
        m.insert(format!("switchable_{}", i), asset_entry(chart_dir, p));
    }
    Value::Object(m)
}

pub fn build_output(
    source_file: &Path,
    raw_map: &KShootMap,
    bd: &BeatmapData,
) -> Value {
    let chart_dir = source_file.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
    let s = &bd.settings;

    let ver_raw = bd.ver.clone().unwrap_or_default();
    let is_v2 = {
        let v = ver_raw.trim().trim_start_matches('v');
        v.starts_with('2') || bd.ver_compat.as_deref().map(|c| c.starts_with('2')).unwrap_or(false)
    };

    let end_time = bd.objects.last().map(|o| o.time()).unwrap_or(0);
    let mode_bpm = mode_bpm_x100(&bd.timing_points, end_time);
    let bpm_min = bd.timing_points.iter().map(|t| t.bpm()).fold(f64::INFINITY, f64::min);
    let bpm_max = bd.timing_points.iter().map(|t| t.bpm()).fold(f64::NEG_INFINITY, f64::max);

    let mut button_counts = [0usize; 6];
    let mut hold_counts = [0usize; 6];
    let mut laser_counts = [0usize; 2];
    let mut slam_counts = [0usize; 2];
    let mut event_count = 0usize;
    for obj in &bd.objects {
        match obj {
            ObjectState::Button(o) => button_counts[o.index as usize] += 1,
            ObjectState::Hold(o) => hold_counts[o.index as usize] += 1,
            ObjectState::Laser(o) => {
                laser_counts[o.index as usize] += 1;
                if o.flags & laser_flags::INSTANT != 0 {
                    slam_counts[o.index as usize] += 1;
                }
            }
            ObjectState::Event(_) => event_count += 1,
        }
    }

    let mut header = Map::new();
    for (k, v) in &raw_map.settings {
        header.insert(k.clone(), json!(v));
    }

    let timing_points: Vec<Value> = bd
        .timing_points
        .iter()
        .map(|tp| {
            json!({
                "time": tp.time,
                "bpm": tp.bpm(),
                "numerator": tp.numerator,
                "denominator": tp.denominator,
                "tickrate_offset": tp.tickrate_offset,
                "bar_duration_ms": tp.bar_duration(),
            })
        })
        .collect();

    let objects: Vec<Value> = bd
        .objects
        .iter()
        .enumerate()
        .map(|(id, obj)| object_to_json(id, obj, &bd.object_links[id]))
        .collect();

    json!({
        "format": "ksm-loader/1",
        "source_file": source_file.display().to_string(),
        "encoding": raw_map.encoding,
        "chart": {
            "type": "ksh",
            "version_raw": if ver_raw.is_empty() { Value::Null } else { json!(ver_raw) },
            "version_compat_raw": bd.ver_compat.clone().map(Value::String).unwrap_or(Value::Null),
            "major": if is_v2 { "v2" } else { "v1" },
            "is_v2": is_v2,
        },
        "header": header,
        "meta": {
            "title": s.title,
            "artist": s.artist,
            "effector": s.effector,
            "illustrator": s.illustrator,
            "bpm": s.bpm,
            "level": s.level,
            "difficulty": difficulty_name(s.difficulty),
            "total": s.total,
        },
        "audio": {
            "offset_ms": s.offset,
            "preview_offset_ms": s.preview_offset,
            "preview_duration_ms": s.preview_duration,
            "music_volume": s.music_volume,
            "slam_volume": s.slam_volume,
            "laser_effect_mix": s.laser_effect_mix,
            "speed_bpm": s.speed_bpm,
            "files": {
                "no_fx": s.audio_no_fx,
                "fx": s.audio_fx,
                "laser": s.audio_laser,
                "both": s.audio_both,
            },
        },
        "timing": {
            "tick_resolution": TICK_RESOLUTION,
            "points": timing_points,
            "bpm": {
                "mode": mode_bpm as f64 / 100.0,
                "min": bpm_min,
                "max": bpm_max,
            },
        },
        "objects": objects,
        "graphs": {
            "zoom_bottom": graph_to_json(&bd.graphs.zoom_bottom),
            "zoom_top": graph_to_json(&bd.graphs.zoom_top),
            "zoom_side": graph_to_json(&bd.graphs.shift_x),
            "tilt": graph_to_json(&bd.graphs.rotation_z),
            "scroll_speed": graph_to_json(&bd.graphs.scroll_speed),
            "rotation_deg": graph_to_json(&bd.graphs.rotation_deg),
            "rotation_deg_highway": graph_to_json(&bd.graphs.rotation_deg_highway),
            "rotation_deg_jdgline": graph_to_json(&bd.graphs.rotation_deg_jdgline),
            "rotation_deg_layer": graph_to_json(&bd.graphs.rotation_deg_layer),
            "highway_wipe": graph_to_json(&bd.graphs.highway_wipe),
            "center_split": graph_to_json(&bd.center_split),
        },
        "lane_toggle_points": bd.lane_toggle_points.iter().map(|p| json!({"time": p.time, "duration": p.duration})).collect::<Vec<_>>(),
        "sample_paths": bd.sample_paths,
        "switchable_paths": bd.switchable_paths,
        "effects": {
            "laser_effect": {
                "type": effect_type_name(s.laser_effect_type),
                "mix": s.laser_effect_mix,
            },
            "custom_effects": bd.custom_effects.iter().map(custom_effect_to_json).collect::<Vec<_>>(),
            "custom_filters": bd.custom_filters.iter().map(custom_effect_to_json).collect::<Vec<_>>(),
        },
        "cam_definitions": bd.cam_definitions.iter().map(cam_to_json).collect::<Vec<_>>(),
        "assets": assets_to_json(&chart_dir, s, bd),
        "stats": {
            "objects": bd.objects.len(),
            "buttons": button_counts,
            "holds": hold_counts,
            "lasers": laser_counts,
            "slams": slam_counts,
            "events": event_count,
            "timing_points": bd.timing_points.len(),
            "duration_ms": end_time,
        },
        "warnings": bd.warnings,
    })
}
