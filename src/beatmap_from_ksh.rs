// Faithful port of USC Beatmap/src/BeatmapFromKSH.cpp (m_ProcessKShootMap) with
// extensions for the official KSM chart format v2 spec (kshootmania/ksm-chart-format):
//   - rotation_deg / rotation_deg_highway / rotation_deg_jdgline / rotation_deg_layer / highway_wipe graphs
//   - *_curve interpolation options
//   - #define_cam / cam_slam_l / cam_slam_r / cam_play events
//   - chokkakuse (slam sound) events
//   - spin second parameters (rotations / max degree / swing scale+reps+decay)
//   - ver=200 SideChain release_time default change
//   - 'P' legacy FX char (PitchShift) from the official spec

use crate::audio_effects::*;
use crate::kshootmap::{c_atof, c_atol, KShootCamDefinition, KShootMap};
use crate::line_graph::LineGraph;
use crate::objects::*;

#[derive(Clone, Debug)]
pub struct ParsedSettings {
    pub title: String,
    pub artist: String,
    pub effector: String,
    pub illustrator: String,
    pub bpm: String,
    pub offset: MapTime,
    pub audio_no_fx: String,
    pub audio_fx: Option<String>,
    pub audio_laser: Option<String>, // v2: third file in `m`
    pub audio_both: Option<String>,  // v2: fourth file in `m`
    pub jacket_path: String,
    pub background_path: String,
    pub foreground_path: String,
    pub level: u8,
    pub difficulty: u8,
    pub total: u16,
    pub preview_offset: MapTime,
    pub preview_duration: MapTime,
    pub slam_volume: f32,
    pub laser_effect_mix: f32,
    pub music_volume: f32,
    pub speed_bpm: f64,
    pub laser_effect_type: u16,
}

impl Default for ParsedSettings {
    fn default() -> Self {
        ParsedSettings {
            title: String::new(),
            artist: String::new(),
            effector: String::new(),
            illustrator: String::new(),
            bpm: String::new(),
            offset: 0,
            audio_no_fx: String::new(),
            audio_fx: None,
            audio_laser: None,
            audio_both: None,
            jacket_path: String::new(),
            background_path: String::new(),
            foreground_path: String::new(),
            level: 0,
            difficulty: 0,
            total: 0,
            preview_offset: 0,
            preview_duration: 0,
            slam_volume: 1.0,
            laser_effect_mix: 1.0,
            music_volume: 1.0,
            speed_bpm: -1.0,
            laser_effect_type: EFFECT_PEAKING,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CustomEffectEntry {
    pub type_id: u16,
    pub name: String, // user-defined name (or builtin name for builtin overrides)
    pub effect: AudioEffect,
}

pub struct GraphBundle {
    pub zoom_bottom: LineGraph,
    pub zoom_top: LineGraph,
    pub shift_x: LineGraph,    // zoom_side
    pub rotation_z: LineGraph, // manual tilt
    pub scroll_speed: LineGraph,
    // ---- v2 ----
    pub rotation_deg: LineGraph,
    pub rotation_deg_highway: LineGraph,
    pub rotation_deg_jdgline: LineGraph,
    pub rotation_deg_layer: LineGraph,
    pub highway_wipe: LineGraph,
}

impl GraphBundle {
    fn new() -> Self {
        GraphBundle {
            zoom_bottom: LineGraph::new(0.0),
            zoom_top: LineGraph::new(0.0),
            shift_x: LineGraph::new(0.0),
            rotation_z: LineGraph::new(0.0),
            scroll_speed: LineGraph::new(1.0),
            rotation_deg: LineGraph::new(0.0),
            rotation_deg_highway: LineGraph::new(0.0),
            rotation_deg_jdgline: LineGraph::new(0.0),
            rotation_deg_layer: LineGraph::new(0.0),
            highway_wipe: LineGraph::new(0.0),
        }
    }
}

pub struct BeatmapData {
    pub settings: ParsedSettings,
    pub timing_points: Vec<TimingPoint>,
    /// objects in sorted order (USC ObjectState::SortArray); prev/next resolved in `object_links`
    pub objects: Vec<ObjectState>,
    /// per object: (prev_output_id, next_output_id) — None when unlinked
    pub object_links: Vec<(Option<u32>, Option<u32>)>,
    pub graphs: GraphBundle,
    pub center_split: LineGraph,
    pub lane_toggle_points: Vec<LaneHideTogglePoint>,
    pub sample_paths: Vec<String>,
    pub switchable_paths: Vec<String>,
    pub custom_effects: Vec<CustomEffectEntry>,
    pub custom_filters: Vec<CustomEffectEntry>,
    pub cam_definitions: Vec<KShootCamDefinition>,
    pub warnings: Vec<String>,
    pub encoding: &'static str,
    pub ver: Option<String>,
    pub ver_compat: Option<String>,
}

// ----------------------------------------------------------------------------------
// temp states (ports of TempButtonState / TempLaserState)

struct TempButtonState {
    start_tick: u32,
    start_block: u32,
    start_tick_in_block: u32,
    num_ticks: u32,
    effect_type: u16,
    effect_params: [i16; 2],
    fine_snap: bool,
    last_hold_object: Option<u32>,
    sample_index: u8,
    using_sample: bool,
    sample_volume: f32,
}

impl TempButtonState {
    fn new(current_tick: u32, block: u32, tick_in_block: u32) -> Self {
        TempButtonState {
            start_tick: current_tick,
            start_block: block,
            start_tick_in_block: tick_in_block,
            num_ticks: 0,
            effect_type: EFFECT_NONE,
            effect_params: [0, 0],
            fine_snap: false,
            last_hold_object: None,
            sample_index: 0xFF,
            using_sample: false,
            sample_volume: 1.0,
        }
    }
}

struct TempLaserState {
    start_tick: u32,
    absolute_start_tick: u32,
    start_block: u32,
    start_tick_in_block: u32,
    num_ticks: u32,
    spin_is_bounce: bool,
    spin_type: u8, // 0 = none
    spin_duration: u32,
    spin_bounce_amplitude: u32,
    spin_bounce_frequency: u32,
    spin_bounce_decay: u32,
    spin_rotations: Option<u32>,  // v2: full spin 2nd param
    spin_max_degree: Option<f32>, // v2: half spin 2nd param
    start_position: f32,
    last: Option<u32>, // arena index of previous segment
}

impl TempLaserState {
    fn new(start_tick: u32, absolute_start_tick: u32, block: u32, tick_in_block: u32) -> Self {
        TempLaserState {
            start_tick,
            absolute_start_tick,
            start_block: block,
            start_tick_in_block: tick_in_block,
            num_ticks: 0,
            spin_is_bounce: false,
            spin_type: 0,
            spin_duration: 0,
            spin_bounce_amplitude: 0,
            spin_bounce_frequency: 0,
            spin_bounce_decay: 0,
            spin_rotations: None,
            spin_max_degree: None,
            start_position: 0.0,
            last: None,
        }
    }
}

// ----------------------------------------------------------------------------------
// MultiParam (ports of MultiParam / ParseParam)

#[derive(Clone, Copy, Debug, PartialEq)]
enum ParamType {
    Float,
    Samples,
    Milliseconds,
    Int,
}

#[derive(Clone, Copy, Debug)]
struct MultiParam {
    ptype: ParamType,
    fval: f64,
    ival: i64,
}

#[derive(Clone, Copy, Debug)]
struct MultiParamRange {
    a: MultiParam,
    b: MultiParam,
    is_range: bool,
}

/// USC ParseParam — the order of checks matters and is preserved exactly.
fn parse_param(input: &str) -> MultiParam {
    let mut ret = MultiParam { ptype: ParamType::Int, fval: 0.0, ival: 0 };
    if input.contains('/') {
        ret.ptype = ParamType::Float;
        let (a, b) = match input.split_once('/') {
            Some((a, b)) => (a, b),
            None => (input, ""),
        };
        ret.fval = c_atof(a) / c_atof(b);
    } else if input.contains("samples") {
        ret.ptype = ParamType::Samples;
        ret.ival = c_atol(input);
    } else if input.contains("ms") {
        ret.ptype = ParamType::Milliseconds;
        ret.ival = c_atof(input) as i64;
    } else if input.contains('s') {
        ret.ptype = ParamType::Milliseconds;
        ret.ival = (c_atof(input) * 1000.0) as i64;
    } else if input.contains('%') {
        ret.ptype = ParamType::Float;
        ret.fval = c_atol(input) as f64 / 100.0;
    } else if input.contains('.') {
        ret.ptype = ParamType::Float;
        ret.fval = c_atof(input);
    } else {
        ret.ptype = ParamType::Int;
        ret.ival = c_atol(input);
    }
    ret
}

impl MultiParam {
    fn as_f32(&self) -> f32 {
        match self.ptype {
            ParamType::Float => self.fval as f32,
            _ => self.ival as f32,
        }
    }
    fn to_float_param(&self, other: Option<&MultiParam>) -> EffectParam<f32> {
        match other {
            Some(b) => EffectParam::range(self.as_f32(), b.as_f32(), EaseKind::Linear),
            None => EffectParam::single_f(self.as_f32()),
        }
    }
    fn to_duration_param(&self, other: Option<&MultiParam>) -> EffectParam<DurationVal> {
        let conv = |p: &MultiParam| match p.ptype {
            ParamType::Milliseconds => DurationVal::Time(p.ival as i32),
            // Int and Samples fall back to rate semantics (USC behavior)
            _ => DurationVal::Rate(p.ival as f32),
        };
        match other {
            Some(b) => EffectParam::range(conv(self), conv(b), EaseKind::Linear),
            None => EffectParam::single(conv(self)),
        }
    }
    fn to_samples_param(&self, other: Option<&MultiParam>) -> EffectParam<i32> {
        match other {
            Some(b) => EffectParam::range(self.ival as i32, b.ival as i32, EaseKind::Linear),
            None => EffectParam::single(self.ival as i32),
        }
    }
}

fn upsert_param(params: &mut Vec<(String, MultiParamRange)>, k: String, v: MultiParamRange) {
    if let Some(entry) = params.iter_mut().find(|(ek, _)| *ek == k) {
        entry.1 = v;
    } else {
        params.push((k, v));
    }
}

fn range_b(p: &MultiParamRange) -> Option<&MultiParam> {
    if p.is_range {
        Some(&p.b)
    } else {
        None
    }
}

/// USC ParseCustomEffect — builds an AudioEffect from a #define_fx/#define_filter body.
fn parse_custom_effect(
    def: &crate::kshootmap::KShootEffectDefinition,
    switchable_paths: &mut Vec<String>,
    ksh_version: i64,
    warnings: &mut Vec<String>,
) -> AudioEffect {
    let mut effect = AudioEffect::default();
    let mut type_set = false;
    let mut params: Vec<(String, MultiParamRange)> = Vec::new();
    let mut release_time_set = false;

    for (key, value) in &def.parameters {
        if key == "type" {
            match builtin_effect_id(value) {
                Some(t) => {
                    effect = default_effect(t);
                    type_set = true;
                }
                None => {
                    warnings.push(format!("Unknown base effect type for custom effect type: {}", value));
                    continue;
                }
            }
        } else if key == "fileName" {
            // Special case for SwitchAudio effect
            let index = match switchable_paths.iter().position(|p| p == value) {
                Some(i) => i as i64,
                None => {
                    switchable_paths.push(value.clone());
                    (switchable_paths.len() - 1) as i64
                }
            };
            let mp = MultiParam { ptype: ParamType::Int, fval: 0.0, ival: index };
            upsert_param(&mut params, "index".to_string(), MultiParamRange { a: mp, b: mp, is_range: false });
            continue;
        } else {
            // strip laser-trigger syntax "off>on" — USC keeps only the laser-active value
            let param: &str = match value.char_indices().skip(1).find(|(_, c)| *c == '>') {
                Some((idx, _)) => &value[idx + 1..],
                None => value,
            };
            let split_idx = param.char_indices().skip(1).find(|(_, c)| *c == '-').map(|(i, _)| i);
            match split_idx {
                Some(idx) => {
                    let a = parse_param(&param[..idx]);
                    let b = parse_param(&param[idx + 1..]);
                    if a.ptype != b.ptype {
                        warnings.push(format!(
                            "Non matching parameters types \"[{}, {}]\" for key: {}",
                            &param[..idx], &param[idx + 1..], key
                        ));
                        continue;
                    }
                    upsert_param(&mut params, key.clone(), MultiParamRange { a, b, is_range: true });
                }
                None => {
                    let p = parse_param(param);
                    upsert_param(&mut params, key.clone(), MultiParamRange { a: p, b: p, is_range: false });
                }
            }
            if key == "releaseTime" {
                release_time_set = true;
            }
        }
    }

    if !type_set {
        warnings.push(format!("Type not set for custom effect type: {}", def.type_name));
        return effect;
    }

    // v2 (ver=200): user-defined SideChain default release_time changes from 1/16 to 1/8
    if effect.effect_type == EFFECT_SIDECHAIN && !release_time_set && ksh_version >= 200 {
        effect.sidechain_release = Some(EffectParam::single(DurationVal::Rate(0.125)));
    }

    let find = |name: &str| -> Option<&MultiParamRange> {
        params.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    };
    let is_range = range_b;

    if let Some(p) = find("mix") {
        effect.mix = p.a.to_float_param(is_range(p));
    }

    match effect.effect_type {
        EFFECT_PITCHSHIFT => {
            if let Some(p) = find("pitch") {
                effect.pitchshift_amount = Some(p.a.to_float_param(is_range(p)));
            }
        }
        EFFECT_BITCRUSH => {
            if let Some(p) = find("amount") {
                if p.a.ptype == ParamType::Samples {
                    effect.bitcrusher_reduction = Some(p.a.to_samples_param(is_range(p)));
                }
            }
        }
        EFFECT_ECHO => {
            if let Some(p) = find("waveLength") {
                effect.duration = p.a.to_duration_param(is_range(p));
            }
            if let Some(p) = find("feedbackLevel") {
                effect.echo_feedback = Some(p.a.to_float_param(is_range(p)));
            }
        }
        EFFECT_PHASER => {
            if let Some(p) = find("period") {
                effect.duration = p.a.to_duration_param(is_range(p));
            }
            if let Some(p) = find("stage") {
                effect.phaser_stage = Some(p.a.to_samples_param(is_range(p)));
            }
            for (target, name) in [
                (&mut effect.phaser_min, "loFreq"),
                (&mut effect.phaser_max, "hiFreq"),
                (&mut effect.phaser_q, "Q"),
                (&mut effect.phaser_feedback, "feedback"),
                (&mut effect.phaser_stereo_width, "stereoWidth"),
                (&mut effect.phaser_hi_cut_gain, "hiCutGain"),
            ] {
                if let Some(p) = find(name) {
                    *target = Some(p.a.to_float_param(is_range(p)));
                }
            }
        }
        EFFECT_FLANGER => {
            if let Some(p) = find("period") {
                effect.duration = p.a.to_duration_param(is_range(p));
            }
            if let Some(p) = find("depth") {
                effect.flanger_depth = Some(p.a.to_samples_param(is_range(p)));
            }
            if let Some(p) = find("delay") {
                effect.flanger_offset = Some(p.a.to_samples_param(is_range(p)));
            }
            for (target, name) in [
                (&mut effect.flanger_feedback, "feedback"),
                (&mut effect.flanger_stereo_width, "stereoWidth"),
                (&mut effect.flanger_volume, "volume"),
            ] {
                if let Some(p) = find(name) {
                    *target = Some(p.a.to_float_param(is_range(p)));
                }
            }
        }
        EFFECT_GATE => {
            if let Some(p) = find("waveLength") {
                effect.duration = p.a.to_duration_param(is_range(p));
            }
            if let Some(p) = find("rate") {
                effect.gate_gate = Some(p.a.to_float_param(is_range(p)));
            }
        }
        EFFECT_RETRIGGER => {
            if let Some(p) = find("waveLength") {
                effect.duration = p.a.to_duration_param(is_range(p));
            }
            if let Some(p) = find("rate") {
                effect.retrigger_gate = Some(p.a.to_float_param(is_range(p)));
            }
            if let Some(p) = find("updatePeriod") {
                effect.retrigger_reset = Some(p.a.to_duration_param(is_range(p)));
            }
        }
        EFFECT_WOBBLE => {
            if let Some(p) = find("waveLength") {
                effect.duration = p.a.to_duration_param(is_range(p));
            }
            for (target, name) in [
                (&mut effect.wobble_min, "loFreq"),
                (&mut effect.wobble_max, "hiFreq"),
                (&mut effect.wobble_q, "Q"),
            ] {
                if let Some(p) = find(name) {
                    *target = Some(p.a.to_float_param(is_range(p)));
                }
            }
        }
        EFFECT_SIDECHAIN => {
            if let Some(p) = find("period") {
                effect.duration = p.a.to_duration_param(is_range(p));
            }
            for (target, name) in [
                (&mut effect.sidechain_attack, "attackTime"),
                (&mut effect.sidechain_hold, "holdTime"),
                (&mut effect.sidechain_release, "releaseTime"),
            ] {
                if let Some(p) = find(name) {
                    *target = Some(p.a.to_duration_param(is_range(p)));
                }
            }
            if let Some(p) = find("ratio") {
                effect.sidechain_ratio = Some(p.a.to_float_param(is_range(p)));
            }
        }
        EFFECT_TAPESTOP => {
            if let Some(p) = find("speed") {
                effect.duration = p.a.to_duration_param(is_range(p));
            }
        }
        EFFECT_SWITCH_AUDIO => {
            if let Some(p) = find("index") {
                effect.switchaudio_index = Some(p.a.to_samples_param(is_range(p)));
            }
        }
        _ => {}
    }

    effect
}

// ----------------------------------------------------------------------------------
// processor

struct Proc {
    // timing
    timing_points: Vec<TimingPoint>,
    timing_point_ticks: Vec<u32>,
    curr_tp: usize,
    ref_ind: usize,
    ref_time: f64,
    // objects
    arena: Vec<ObjectState>,
    button_states: Vec<Option<TempButtonState>>,
    laser_states: Vec<Option<TempLaserState>>,
    current_button_effect_types: [u16; 2],
    current_button_effect_params: [i16; 4],
    laser_ranges: [f32; 2],
    last_laser_point_time: [MapTime; 2],
    stops: Vec<(MapTime, MapTime, bool)>,
    is_manual_tilt: bool,
    // outputs
    graphs: GraphBundle,
    center_split: LineGraph,
    lane_toggle_points: Vec<LaneHideTogglePoint>,
    sample_paths: Vec<String>,
    switchable_paths: Vec<String>,
    custom_audio_effects: Vec<CustomEffectEntry>,
    custom_audio_filters: Vec<CustomEffectEntry>,
    warnings: Vec<String>,
    // maps
    effect_type_map: EffectTypeMap,
    filter_type_map: EffectTypeMap,
    // loop state
    last_map_time: MapTime,
    current_tick: u32,
}

impl Proc {
    fn tick_to_map_time(&mut self, tick: u32) -> MapTime {
        if (tick as usize) < self.timing_point_ticks[self.ref_ind] as usize {
            self.ref_ind = 0;
            self.ref_time = self.timing_points[0].time as f64;
        }
        while self.ref_ind + 1 < self.timing_point_ticks.len() && self.timing_point_ticks[self.ref_ind + 1] <= tick {
            let diff = self.timing_point_ticks[self.ref_ind + 1] - self.timing_point_ticks[self.ref_ind];
            self.ref_time += ms_from_ticks(diff as f64, self.timing_points[self.ref_ind].bpm(), TICK_RESOLUTION as f64);
            self.ref_ind += 1;
        }
        let tick_diff = tick - self.timing_point_ticks[self.ref_ind];
        let map_time = self.ref_time + ms_from_ticks(tick_diff as f64, self.timing_points[self.ref_ind].bpm(), TICK_RESOLUTION as f64);
        map_time.round() as MapTime
    }

    /// port of the AddTimingPoint lambda
    fn add_timing_point(&mut self, new_duration: f64, new_num: u32, new_denom: u32, tickrate_offset: i8, map_time: MapTime) {
        if self.timing_points[self.curr_tp].time != map_time {
            let mut new_tp = self.timing_points[self.curr_tp].clone();
            new_tp.time = map_time;
            self.timing_points.push(new_tp);
            self.timing_point_ticks.push(self.current_tick);
            self.curr_tp = self.timing_points.len() - 1;
        }
        let last = self.timing_points.last_mut().unwrap();
        last.numerator = new_num.clamp(0, 255) as u8;
        last.denominator = new_denom.clamp(0, 255) as u8;
        last.beat_duration = new_duration;
        last.tickrate_offset = tickrate_offset;
    }

    fn parse_filter_type(&mut self, str_val: &str) -> u16 {
        match str_val {
            "hpf1" => EFFECT_HPF,
            "lpf1" => EFFECT_LPF,
            "fx;bitc" | "bitc" => EFFECT_BITCRUSH,
            "peak" => EFFECT_PEAKING,
            _ => match self.filter_type_map.find(str_val) {
                Some(t) => t,
                None => {
                    self.warnings.push(format!("[KSH] Unknown filter type: {}", str_val));
                    EFFECT_NONE
                }
            },
        }
    }

    /// port of ParseFXAndParameters lambda
    fn parse_fx_and_parameters(&mut self, input: &str, params_out: &mut [i16; 2]) -> u16 {
        params_out[0] = -1;
        params_out[1] = -1;
        let effect_name = match input.split_once(';') {
            Some((name, _)) => name.trim().to_string(),
            None => input.trim().to_string(),
        };
        if effect_name.is_empty() {
            return EFFECT_NONE;
        }
        let effect_type = match self.effect_type_map.find(&effect_name) {
            Some(t) => t,
            None => {
                self.warnings.push(format!("Invalid custom effect name in ksh map: {}", effect_name));
                return EFFECT_NONE;
            }
        };
        if input.contains(';') {
            let effect_params = &input[input.find(';').unwrap() + 1..];
            match effect_params.split_once(';') {
                Some((a, b)) => {
                    params_out[0] = c_atol(a) as i16;
                    params_out[1] = c_atol(b) as i16;
                }
                None => {
                    params_out[0] = c_atol(effect_params) as i16;
                }
            }
        } else if effect_type < EFFECT_USER_DEFINED0 {
            if effect_type == EFFECT_FLANGER {
                params_out[0] = 45;
                params_out[1] = 15;
            }
        } else if let Some(ce) = self.custom_audio_effects.iter().find(|e| e.type_id == effect_type) {
            set_default_effect_params(&ce.effect, params_out);
        }
        effect_type
    }

    /// port of the CreateButton lambda — returns arena idx of a created HOLD (else None)
    fn create_button(&mut self, i: usize, map_time: MapTime) -> Option<u32> {
        let state = self.button_states[i].take()?;
        let start_time = self.tick_to_map_time(state.start_tick);
        if state.num_ticks > 0 && state.fine_snap {
            // HoldObjectState
            let obj = HoldObj {
                time: start_time,
                index: i as u8,
                // C++ default-constructs the Button base for holds — sample info is NOT copied
                has_sample: false,
                sample_index: 0xFF,
                sample_volume: 1.0,
                duration: map_time - start_time,
                effect_type: state.effect_type,
                effect_params: state.effect_params,
                prev: state.last_hold_object,
                next: None,
                block: state.start_block,
                tick_in_block: state.start_tick_in_block,
            };
            let idx = self.arena.len() as u32;
            if let Some(prev_idx) = state.last_hold_object {
                if let ObjectState::Hold(prev) = &mut self.arena[prev_idx as usize] {
                    prev.next = Some(idx);
                }
            }
            self.arena.push(ObjectState::Hold(obj));
            Some(idx)
        } else {
            // ButtonObjectState
            let obj = ButtonObj {
                time: start_time,
                index: i as u8,
                has_sample: state.using_sample,
                sample_index: state.sample_index,
                sample_volume: state.sample_volume,
                block: state.start_block,
                tick_in_block: state.start_tick_in_block,
            };
            self.arena.push(ObjectState::Button(obj));
            None
        }
    }

    /// port of the CreateLaserSegment lambda
    fn create_laser_segment(
        &mut self,
        i: usize,
        end_pos: f32,
        map_time: MapTime,
        current_tick: u32,
    ) -> Option<u32> {
        let st = self.laser_states[i].take()?;
        let laser_range = self.laser_ranges[i];
        let last_laser_point_time = self.last_laser_point_time[i];

        let start_time = self.tick_to_map_time(st.start_tick);
        let mut obj = LaserObj {
            time: start_time,
            duration: map_time - start_time,
            index: i as u8,
            flags: 0,
            points: [st.start_position, end_pos],
            tick: st.start_tick,
            spin: SpinStruct::default(),
            prev: st.last,
            next: None,
            block: st.start_block,
            tick_in_block: st.start_tick_in_block,
        };

        let tick_duration = current_tick.wrapping_sub(st.absolute_start_tick);
        if laser_range > 1.0 {
            obj.flags |= laser_flags::EXTENDED;
        }
        let laser_slam_threshold = TICK_RESOLUTION / 8;
        let last_slam = st
            .last
            .map(|li| matches!(&self.arena[li as usize], ObjectState::Laser(lo) if lo.flags & laser_flags::INSTANT != 0))
            .unwrap_or(false);

        if tick_duration <= laser_slam_threshold && obj.points[1] != obj.points[0] {
            obj.flags |= laser_flags::INSTANT;
            obj.time = self.tick_to_map_time(st.absolute_start_tick);
            obj.tick = st.absolute_start_tick;
            if st.spin_type != 0 {
                obj.spin.duration = st.spin_duration;
                obj.spin.amplitude = st.spin_bounce_amplitude;
                obj.spin.frequency = st.spin_bounce_frequency;
                obj.spin.decay = st.spin_bounce_decay;
                obj.spin.rotations = st.spin_rotations;
                obj.spin.max_degree = st.spin_max_degree;
                obj.spin.spin_type = if st.spin_is_bounce {
                    SpinType::Bounce
                } else {
                    match st.spin_type as char {
                        '(' | ')' => SpinType::Full,
                        '<' | '>' => SpinType::Quarter,
                        _ => SpinType::None,
                    }
                };
                obj.spin.direction = match st.spin_type as char {
                    '<' | '(' => -1.0,
                    ')' | '>' => 1.0,
                    _ => 0.0,
                };
            }
        }

        // link to previous segment
        if let Some(prev_idx) = st.last {
            let prev_time = match &self.arena[prev_idx as usize] {
                ObjectState::Laser(prev) => prev.time,
                _ => 0,
            };
            let actual_prev_duration = obj.time - prev_time;
            if let ObjectState::Laser(prev) = &mut self.arena[prev_idx as usize] {
                if prev.duration != actual_prev_duration {
                    prev.duration = actual_prev_duration;
                }
            }
        }

        let obj_idx: u32;
        if obj.flags & laser_flags::INSTANT != 0 && last_slam {
            // add short straight segment between consecutive slams
            let prev_idx = st.last.unwrap();
            let (prev_time, prev_flags, prev_index) = match &self.arena[prev_idx as usize] {
                ObjectState::Laser(prev) => (prev.time, prev.flags, prev.index),
                _ => (0, 0, 0),
            };
            let mut midobj = LaserObj {
                time: prev_time,
                duration: last_laser_point_time - prev_time,
                index: prev_index,
                flags: prev_flags & !laser_flags::INSTANT,
                points: [obj.points[0], obj.points[0]],
                tick: 0,
                spin: SpinStruct::default(),
                prev: Some(prev_idx),
                next: None,
                block: 0,
                tick_in_block: 0,
            };
            obj.time = last_laser_point_time;
            // relink: prev -> midobj -> obj
            if let ObjectState::Laser(prev) = &mut self.arena[prev_idx as usize] {
                prev.next = None; // updated after midobj push below
            }
            let mid_idx = self.arena.len() as u32;
            midobj.next = None; // set to obj once obj is pushed
            if let ObjectState::Laser(prev) = &mut self.arena[prev_idx as usize] {
                prev.next = Some(mid_idx);
            }
            obj.prev = Some(mid_idx);
            self.arena.push(ObjectState::Laser(midobj));
            let obj_idx_tmp = self.arena.len() as u32;
            if let ObjectState::Laser(mid) = &mut self.arena[mid_idx as usize] {
                mid.next = Some(obj_idx_tmp);
            }
            obj_idx = obj_idx_tmp;
            self.arena.push(ObjectState::Laser(obj));
        } else {
            let next_idx = self.arena.len() as u32;
            if let Some(prev_idx) = st.last {
                if let ObjectState::Laser(prev) = &mut self.arena[prev_idx as usize] {
                    prev.next = Some(next_idx);
                }
            }
            obj_idx = next_idx;
            self.arena.push(ObjectState::Laser(obj));
        }
        Some(obj_idx)
    }
}

/// main conversion — port of Beatmap::m_ProcessKShootMap
pub fn process_kshoot_map(map: &KShootMap, mut warnings: Vec<String>) -> Result<BeatmapData, String> {
    let mut p = Proc {
        timing_points: Vec::new(),
        timing_point_ticks: vec![0],
        curr_tp: 0,
        ref_ind: 0,
        ref_time: 0.0,
        arena: Vec::new(),
        button_states: (0..6).map(|_| None).collect(),
        laser_states: (0..2).map(|_| None).collect(),
        current_button_effect_types: [EFFECT_NONE, EFFECT_NONE],
        current_button_effect_params: [-1, -1, -1, -1],
        laser_ranges: [1.0, 1.0],
        last_laser_point_time: [0, 0],
        stops: Vec::new(),
        is_manual_tilt: false,
        graphs: GraphBundle::new(),
        center_split: LineGraph::new(0.0),
        lane_toggle_points: vec![LaneHideTogglePoint { time: 0, duration: 1 }],
        sample_paths: Vec::new(),
        switchable_paths: Vec::new(),
        custom_audio_effects: Vec::new(),
        custom_audio_filters: Vec::new(),
        warnings: Vec::new(),
        effect_type_map: EffectTypeMap::new(),
        filter_type_map: EffectTypeMap::new(),
        last_map_time: 0,
        current_tick: 0,
    };
    let ksh_version = ksh_version_number(map.setting("ver").or_else(|| map.setting("ver_compat")));

    // ---- custom effects / filters (registered before settings, like USC) ----
    for (name, def) in &map.fx_defines {
        let type_id = p.effect_type_map.find_or_add(name);
        if p.custom_audio_effects.iter().any(|e| e.type_id == type_id) {
            continue;
        }
        let effect = parse_custom_effect(def, &mut p.switchable_paths, ksh_version, &mut p.warnings);
        p.custom_audio_effects.push(CustomEffectEntry { type_id, name: name.clone(), effect });
    }
    for (name, def) in &map.filter_defines {
        let type_id = p.filter_type_map.find_or_add(name);
        if p.custom_audio_filters.iter().any(|e| e.type_id == type_id) {
            continue;
        }
        let effect = parse_custom_effect(def, &mut p.switchable_paths, ksh_version, &mut p.warnings);
        p.custom_audio_filters.push(CustomEffectEntry { type_id, name: name.clone(), effect });
    }

    // ---- settings ----
    let mut settings = ParsedSettings::default();
    for (key, value) in &map.settings {
        match key.as_str() {
            "title" => settings.title = value.clone(),
            "artist" => settings.artist = value.clone(),
            "effect" => settings.effector = value.clone(),
            "illustrator" => settings.illustrator = value.clone(),
            "t" => settings.bpm = value.clone(),
            "jacket" => settings.jacket_path = value.clone(),
            "bg" => settings.background_path = value.clone(),
            "layer" => settings.foreground_path = value.clone(),
            "m" => {
                let parts: Vec<&str> = value.split(';').collect();
                settings.audio_no_fx = parts.first().copied().unwrap_or("").to_string();
                if parts.len() > 1 {
                    settings.audio_fx = Some(parts[1].to_string());
                }
                if parts.len() > 2 {
                    settings.audio_laser = Some(parts[2].to_string());
                }
                if parts.len() > 3 {
                    settings.audio_both = Some(parts[3].to_string());
                }
            }
            "o" => settings.offset = c_atol(value) as MapTime,
            "filtertype" => {
                let t = p.parse_filter_type(value);
                settings.laser_effect_type = t;
            }
            "pfiltergain" => settings.laser_effect_mix = c_atol(value) as f32 / 100.0,
            "chokkakuvol" => settings.slam_volume = c_atol(value) as f32 / 100.0,
            "level" => settings.level = c_atol(value).clamp(0, 255) as u8,
            "difficulty" => {
                settings.difficulty = match value.as_str() {
                    "challenge" => 1,
                    "extended" => 2,
                    "infinite" => 3,
                    _ => 0, // light (USC maps unknown -> 0)
                };
            }
            "po" => settings.preview_offset = c_atol(value) as MapTime,
            "plength" => settings.preview_duration = c_atol(value) as MapTime,
            "total" => settings.total = c_atol(value).clamp(0, 65535) as u16,
            "mvol" => {
                settings.music_volume = c_atol(value) as f32 / 100.0;
                // USC: charts without a `ver` field get music volume scaled by 0.6 (KSM 1.xx quirk)
                if ksh_version < 0 {
                    settings.music_volume *= 0.6;
                }
            }
            "to" => settings.speed_bpm = c_atof(value),
            _ => {}
        }
    }

    // ---- first timing point ----
    {
        let bpm_header = map.setting("t").map(|s| c_atof(s)).unwrap_or(0.0);
        if bpm_header <= 0.0 {
            p.warnings.push("Missing or invalid header BPM (\"t\") — assuming 120".to_string());
        }
        let bpm = if bpm_header > 0.0 { bpm_header } else { 120.0 };
        let first = TimingPoint {
            time: map.setting("o").map(|s| c_atol(s) as MapTime).unwrap_or(0),
            beat_duration: 60000.0 / bpm,
            numerator: 4,
            denominator: 4,
            tickrate_offset: 0,
        };
        p.ref_time = first.time as f64;
        p.timing_points.push(first);
    }

    // ---- main tick loop ----
    let n_blocks = map.blocks.len();
    for (block_idx, block) in map.blocks.iter().enumerate() {
        let n_ticks = block.ticks.len();
        if n_ticks == 0 {
            continue;
        }
        for (tick_idx, tick) in block.ticks.iter().enumerate() {
            let mut fx_sample_volume: [f32; 2] = [1.0, 1.0];
            let mut use_fx_sample: [bool; 2] = [false, false];
            let mut fx_sample_index: [u8; 2] = [0, 0];
            let map_time = p.tick_to_map_time(current_tick_safe(&p));
            let last_tick = block_idx == n_blocks - 1 && tick_idx == n_ticks - 1;
            let mut splitup_hold_notes: [bool; 2] = [false, false];
            let mut tick_setting_index: u32 = 0;

            // ---------------- tick settings ----------------
            for setting in &tick.settings {
                let p_key = setting.key.as_str();
                let p_val = setting.value.as_str();
                match p_key {
                    "beat" => {
                        let (n, d) = match p_val.split_once('/') {
                            Some((n, d)) => (n, d),
                            None => {
                                p.warnings.push(format!("Invalid beat value \"{}\"", p_val));
                                ("4", "4")
                            }
                        };
                        let num = c_atol(n) as u32;
                        let denom = c_atol(d) as u32;
                        let (bd, tro) = {
                            let tp = &p.timing_points[p.curr_tp];
                            (tp.beat_duration, tp.tickrate_offset)
                        };
                        p.add_timing_point(bd, num, denom, tro, map_time);
                    }
                    "t" => {
                        let bpm = c_atof(p_val);
                        if bpm <= 0.0 {
                            p.warnings.push(format!("Invalid BPM change \"{}\" at block {}", p_val, block_idx));
                        } else {
                            let (num, denom, tro) = {
                                let tp = &p.timing_points[p.curr_tp];
                                (tp.numerator as u32, tp.denominator as u32, tp.tickrate_offset)
                            };
                            p.add_timing_point(60000.0 / bpm, num, denom, tro, map_time);
                        }
                    }
                    "tickrate_offset" => {
                        let value = c_atol(p_val).clamp(-128, 127) as i8;
                        let (bd, num, denom) = {
                            let tp = &p.timing_points[p.curr_tp];
                            (tp.beat_duration, tp.numerator as u32, tp.denominator as u32)
                        };
                        p.add_timing_point(bd, num, denom, value, map_time);
                    }
                    "laserrange_l" => p.laser_ranges[0] = 2.0,
                    "laserrange_r" => p.laser_ranges[1] = 2.0,
                    "fx-l" => {
                        let mut pr = [p.current_button_effect_params[0], p.current_button_effect_params[1]];
                        p.current_button_effect_types[0] = p.parse_fx_and_parameters(p_val, &mut pr);
                        p.current_button_effect_params[0] = pr[0];
                        p.current_button_effect_params[1] = pr[1];
                        splitup_hold_notes[0] = true;
                    }
                    "fx-r" => {
                        let mut pr = [p.current_button_effect_params[2], p.current_button_effect_params[3]];
                        p.current_button_effect_types[1] = p.parse_fx_and_parameters(p_val, &mut pr);
                        p.current_button_effect_params[2] = pr[0];
                        p.current_button_effect_params[3] = pr[1];
                        splitup_hold_notes[1] = true;
                    }
                    "fx-l_param1" => {
                        p.current_button_effect_params[0] = c_atol(p_val) as i16;
                        splitup_hold_notes[0] = true;
                    }
                    "fx-r_param1" => {
                        p.current_button_effect_params[2] = c_atol(p_val) as i16;
                        splitup_hold_notes[1] = true;
                    }
                    "filtertype" => {
                        let t = p.parse_filter_type(p_val);
                        push_event(&mut p.arena, map_time, EventKey::LaserEffectType,
                            EventValue::Effect(t), tick_setting_index, p_key, block_idx, tick_idx);
                    }
                    "pfiltergain" => {
                        let gain = c_atol(p_val) as f32 / 100.0;
                        push_event(&mut p.arena, map_time, EventKey::LaserEffectMix,
                            EventValue::Float(gain), tick_setting_index, p_key, block_idx, tick_idx);
                    }
                    "chokkakuvol" => {
                        // NOTE: faithful to USC — chokkakuvol is emitted as LaserEffectMix (not SlamVolume)
                        let vol = c_atol(p_val) as f32 / 100.0;
                        push_event(&mut p.arena, map_time, EventKey::LaserEffectMix,
                            EventValue::Float(vol), tick_setting_index, p_key, block_idx, tick_idx);
                    }
                    "zoom_bottom" => p.graphs.zoom_bottom.insert(map_time, c_atol(p_val) as f64 / 100.0),
                    "zoom_top" => p.graphs.zoom_top.insert(map_time, c_atol(p_val) as f64 / 100.0),
                    "zoom_side" => p.graphs.shift_x.insert(map_time, c_atol(p_val) as f64 / 100.0),
                    "lane_toggle" => p.lane_toggle_points.push(LaneHideTogglePoint {
                        time: map_time,
                        duration: c_atol(p_val) as u32,
                    }),
                    "center_split" => p.center_split.insert(map_time, c_atol(p_val) as f64 / 100.0),
                    "tilt" => {
                        let mut roll_val = TrackRollBehaviour::ZERO;
                        let mut v = p_val.to_string();
                        if let Some(f) = v.find("keep_") {
                            roll_val = TrackRollBehaviour::KEEP;
                            v = v[f + 5..].to_string();
                        }
                        match v.as_str() {
                            "normal" => roll_val = or_flag(roll_val, TrackRollBehaviour::NORMAL),
                            "bigger" | "big" => roll_val = or_flag(roll_val, TrackRollBehaviour::BIGGER),
                            "biggest" => roll_val = or_flag(roll_val, TrackRollBehaviour::BIGGEST),
                            "zero" => {}
                            "keep" => {
                                // deprecated v2 alias: keep_bigger
                                roll_val = or_flag(TrackRollBehaviour::KEEP, TrackRollBehaviour::BIGGER);
                            }
                            _ => {
                                // manual float value (v1.67+ / v2)
                                let rotation = c_atof(&v) * -(10.0 / 360.0);
                                p.graphs.rotation_z.insert(map_time, rotation);
                                p.is_manual_tilt = true;
                            }
                        }
                        if p.is_manual_tilt {
                            p.graphs.rotation_z.extend(map_time);
                        }
                        push_event(&mut p.arena, map_time, EventKey::TrackRollBehaviour,
                            EventValue::Roll(roll_val), tick_setting_index, p_key, block_idx, tick_idx);
                    }
                    "fx-r_se" | "fx-l_se" => {
                        let fxi = if p_key == "fx-r_se" { 1 } else { 0 };
                        use_fx_sample[fxi] = true;
                        if let Some((f, vol)) = p_val.split_once(';') {
                            fx_sample_volume[fxi] = c_atol(vol) as f32 / 100.0;
                            register_sample(&mut p.sample_paths, f, &mut fx_sample_index[fxi]);
                        } else {
                            register_sample(&mut p.sample_paths, p_val, &mut fx_sample_index[fxi]);
                        }
                    }
                    "stop" => {
                        let stop_duration = ((c_atol(p_val) as f32 / 192.0) as f64
                            * p.timing_points[p.curr_tp].beat_duration
                            * 4.0)
                            .round() as MapTime;
                        let mut is_overlapping = false;
                        if let Some(last) = p.stops.last_mut() {
                            if map_time < last.1 {
                                is_overlapping = true;
                                last.2 = true;
                            }
                        }
                        p.stops.push((map_time, map_time + stop_duration, is_overlapping));
                    }
                    "scroll_speed" => {
                        // USC expects integer percent ("100" = 1.0x); the v2 spec uses direct
                        // floats ("1.0"). Values containing '.' are treated as v2 floats.
                        let value = if p_val.contains('.') {
                            c_atof(p_val)
                        } else {
                            c_atol(p_val) as f64 / 100.0
                        };
                        p.graphs.scroll_speed.insert(map_time, value);
                    }
                    // ---- v2 body options ----
                    "rotation_deg" => p.graphs.rotation_deg.insert(map_time, c_atof(p_val)),
                    "rotation_deg_highway" => p.graphs.rotation_deg_highway.insert(map_time, c_atof(p_val)),
                    "rotation_deg_jdgline" => p.graphs.rotation_deg_jdgline.insert(map_time, c_atof(p_val)),
                    "rotation_deg_layer" => p.graphs.rotation_deg_layer.insert(map_time, c_atof(p_val)),
                    "highway_wipe" => p.graphs.highway_wipe.insert(map_time, c_atol(p_val) as f64 / 100.0),
                    "chokkakuse" => {
                        push_event(&mut p.arena, map_time, EventKey::LaserSlamSound,
                            EventValue::SlamSound(p_val.to_string()), tick_setting_index, p_key, block_idx, tick_idx);
                    }
                    "cam_slam_l" | "cam_slam_r" | "cam_play" => {
                        match parse_cam_invocation(p_val) {
                            Ok((name, length, scale)) => {
                                let direction = match p_key {
                                    "cam_slam_l" => -1,
                                    "cam_slam_r" => 1,
                                    _ => 0,
                                };
                                push_event(&mut p.arena, map_time, EventKey::CameraPattern,
                                    EventValue::Camera { name, length, scale, direction },
                                    tick_setting_index, p_key, block_idx, tick_idx);
                            }
                            Err(e) => p.warnings.push(format!("Invalid {} value \"{}\": {}", p_key, p_val, e)),
                        }
                    }
                    "scroll_speed_curve" => apply_curve(&mut p.graphs.scroll_speed, map_time, p_val, block_idx, tick_idx, &mut p.warnings),
                    "zoom_top_curve" => apply_curve(&mut p.graphs.zoom_top, map_time, p_val, block_idx, tick_idx, &mut p.warnings),
                    "zoom_bottom_curve" => apply_curve(&mut p.graphs.zoom_bottom, map_time, p_val, block_idx, tick_idx, &mut p.warnings),
                    "zoom_side_curve" => apply_curve(&mut p.graphs.shift_x, map_time, p_val, block_idx, tick_idx, &mut p.warnings),
                    "tilt_curve" => apply_curve(&mut p.graphs.rotation_z, map_time, p_val, block_idx, tick_idx, &mut p.warnings),
                    "center_split_curve" => apply_curve(&mut p.center_split, map_time, p_val, block_idx, tick_idx, &mut p.warnings),
                    "highway_wipe_curve" => apply_curve(&mut p.graphs.highway_wipe, map_time, p_val, block_idx, tick_idx, &mut p.warnings),
                    "rotation_deg_curve" => apply_curve(&mut p.graphs.rotation_deg, map_time, p_val, block_idx, tick_idx, &mut p.warnings),
                    "rotation_deg_highway_curve" => apply_curve(&mut p.graphs.rotation_deg_highway, map_time, p_val, block_idx, tick_idx, &mut p.warnings),
                    "rotation_deg_jdgline_curve" => apply_curve(&mut p.graphs.rotation_deg_jdgline, map_time, p_val, block_idx, tick_idx, &mut p.warnings),
                    "rotation_deg_layer_curve" => apply_curve(&mut p.graphs.rotation_deg_layer, map_time, p_val, block_idx, tick_idx, &mut p.warnings),
                    "laser_l_curve" | "laser_r_curve" => {
                        if let Some((a, b)) = parse_curve(p_val) {
                            push_event(&mut p.arena, map_time, EventKey::LaserCurve,
                                EventValue::Curve { lane: if p_key == "laser_l_curve" { 0 } else { 1 }, a, b },
                                tick_setting_index, p_key, block_idx, tick_idx);
                        } else {
                            p.warnings.push(format!("Invalid curve value \"{}\"", p_val));
                        }
                    }
                    _ => {
                        p.warnings.push(format!(
                            "[KSH] Unknown map parameter at block {} tick {}: {}",
                            block_idx, tick_idx, p_key
                        ));
                    }
                }
                tick_setting_index += 1;
            }

            // ---------------- button states ----------------
            for i in 0..6usize {
                let c: char = if i < 4 {
                    tick.buttons.chars().nth(i).unwrap_or('0')
                } else {
                    tick.fx.chars().nth(i - 4).unwrap_or('0')
                };
                let mut last_hold_object: Option<u32> = None;

                let is_hold = matches!(&p.button_states[i], Some(s) if s.num_ticks > 0 && s.fine_snap);

                // Split up multiple hold notes (FX holds with changing effects)
                if i > 3 && is_hold && splitup_hold_notes[i - 4] {
                    last_hold_object = p.create_button(i, map_time);
                }

                if c == '0' {
                    if p.button_states[i].is_some() {
                        p.create_button(i, map_time);
                    }
                    if i >= 4 {
                        p.current_button_effect_params[i - 4] = -1;
                    }
                } else if p.button_states[i].is_none() {
                    // Create new hold state
                    let mut state = TempButtonState::new(p.current_tick, block_idx as u32, tick_idx as u32);
                    if last_hold_object.is_some() {
                        state.last_hold_object = last_hold_object;
                    }
                    if i < 4 {
                        // Normal '1' notes are always individual
                        state.fine_snap = c != '1';
                    } else {
                        let bi = i - 4;
                        // FX object '2' is always individual
                        state.fine_snap = c != '2';
                        match c {
                            'B' => {
                                state.effect_type = EFFECT_BITCRUSH;
                                state.effect_params[0] = if p.current_button_effect_params[bi] != -1 {
                                    p.current_button_effect_params[bi]
                                } else {
                                    5
                                };
                            }
                            'G'..='L' => {
                                state.effect_type = EFFECT_GATE;
                                const GATE_PARAMS: [i16; 6] = [4, 8, 16, 32, 12, 24];
                                state.effect_params[0] = GATE_PARAMS[(c as u8 - b'G') as usize];
                            }
                            'S'..='W' => {
                                state.effect_type = EFFECT_RETRIGGER;
                                const RETRIGGER_PARAMS: [i16; 5] = [8, 16, 32, 12, 24];
                                state.effect_params[0] = RETRIGGER_PARAMS[(c as u8 - b'S') as usize];
                            }
                            'Q' => state.effect_type = EFFECT_PHASER,
                            'F' => {
                                state.effect_type = EFFECT_FLANGER;
                                state.effect_params[0] = 5000;
                            }
                            'X' => {
                                state.effect_type = EFFECT_WOBBLE;
                                state.effect_params[0] = 12;
                            }
                            'D' => state.effect_type = EFFECT_SIDECHAIN,
                            'A' => {
                                state.effect_type = EFFECT_TAPESTOP;
                                if p.current_button_effect_params[bi] != -1 {
                                    state.effect_params = [
                                        p.current_button_effect_params[bi * 2],
                                        p.current_button_effect_params[bi * 2 + 1],
                                    ];
                                } else {
                                    state.effect_params[0] = 50;
                                }
                            }
                            'P' => {
                                // official spec legacy char: 'P' = PitchShift (USC didn't map it)
                                state.effect_type = EFFECT_PITCHSHIFT;
                            }
                            '2' => {
                                state.sample_index = fx_sample_index[bi];
                                state.using_sample = use_fx_sample[bi];
                                state.sample_volume = fx_sample_volume[bi];
                            }
                            _ => {
                                // settings method of setting effects+params (v1.60)
                                state.effect_type = p.current_button_effect_types[bi];
                                if p.current_button_effect_params[bi * 2] != -1 {
                                    state.effect_params = [
                                        p.current_button_effect_params[bi * 2],
                                        p.current_button_effect_params[bi * 2 + 1],
                                    ];
                                } else {
                                    state.effect_params[0] =
                                        *default_effect_params(&p.current_button_effect_types[bi]);
                                    state.effect_params[1] = 0;
                                }
                            }
                        }
                    }
                    p.button_states[i] = Some(state);
                } else {
                    let fine_snap = p.button_states[i].as_ref().unwrap().fine_snap;
                    if !fine_snap {
                        // For buttons not using the 1/32 grid
                        p.create_button(i, map_time);
                        let mut state = TempButtonState::new(p.current_tick, block_idx as u32, tick_idx as u32);
                        if i < 4 {
                            state.fine_snap = c != '1';
                        } else {
                            let bi = i - 4;
                            if c == '2' {
                                state.fine_snap = false;
                                state.sample_index = fx_sample_index[bi];
                                state.using_sample = use_fx_sample[bi];
                                state.sample_volume = fx_sample_volume[bi];
                            } else {
                                state.fine_snap = true;
                                state.effect_type = p.current_button_effect_types[bi];
                                state.effect_params = [
                                    p.current_button_effect_params[bi * 2],
                                    p.current_button_effect_params[bi * 2 + 1],
                                ];
                            }
                        }
                        p.button_states[i] = Some(state);
                    } else {
                        // Update current hold state
                        p.button_states[i].as_mut().unwrap().num_ticks += 1;
                    }
                }

                // Terminate last item
                if last_tick && p.button_states[i].is_some() {
                    p.create_button(i, map_time);
                }
            }

            // ---------------- laser states ----------------
            for i in 0..2usize {
                let c: char = tick.laser.chars().nth(i).unwrap_or('-');

                if c == '-' {
                    // Terminate laser
                    p.laser_states[i] = None;
                    p.laser_ranges[i] = 1.0;
                } else if c == ':' {
                    // Update current laser state
                    if let Some(state) = p.laser_states[i].as_mut() {
                        state.num_ticks += 1;
                    }
                } else {
                    let pos = match KShootMap::translate_laser_char(c) {
                        Some(pos) => pos,
                        None => {
                            p.warnings.push(format!(
                                "Invalid laser control point '{}' at block {} tick {}",
                                c, block_idx, tick_idx
                            ));
                            0.0
                        }
                    };
                    let mut last_seg: Option<u32> = None;
                    if p.laser_states[i].is_some() {
                        last_seg = p.create_laser_segment(i, pos, map_time, p.current_tick);
                    }
                    let mut start_tick = p.current_tick;
                    if let Some(li) = last_seg {
                        if let ObjectState::Laser(lo) = &p.arena[li as usize] {
                            if lo.flags & laser_flags::INSTANT != 0 {
                                // in ksh maps there is a 1 tick delay after laser slams
                                start_tick = lo.tick;
                            }
                        }
                    }
                    let mut state = TempLaserState::new(start_tick, p.current_tick, block_idx as u32, tick_idx as u32);
                    state.last = last_seg;
                    state.start_position = pos;

                    // @[Type][Speed] = spin  (v2 adds second parameters)
                    let add = &tick.add;
                    if !add.is_empty() && (add.starts_with('@') || add.starts_with('S')) {
                        let chars: Vec<char> = add.chars().collect();
                        state.spin_is_bounce = chars[0] == 'S';
                        state.spin_type = if chars.len() > 1 { chars[1] as u8 } else { 0 };
                        let rest: String = chars.iter().skip(2).collect();
                        let parts: Vec<&str> = rest.split(';').collect();
                        if state.spin_is_bounce {
                            // swing: duration;scale;repetitions;decay
                            state.spin_duration = c_atol(parts.first().copied().unwrap_or("")) as u32;
                            state.spin_bounce_amplitude = c_atol(parts.get(1).copied().unwrap_or("")) as u32;
                            state.spin_bounce_frequency = c_atol(parts.get(2).copied().unwrap_or("")) as u32;
                            state.spin_bounce_decay = c_atol(parts.get(3).copied().unwrap_or("")) as u32;
                        } else {
                            state.spin_duration = c_atol(parts.first().copied().unwrap_or("")) as u32;
                            match state.spin_type as char {
                                '(' | ')' => {
                                    // full spin 2nd param: number of rotations (default 1)
                                    if let Some(p2) = parts.get(1) {
                                        if !p2.trim().is_empty() {
                                            state.spin_rotations = Some(c_atol(p2) as u32);
                                        }
                                    }
                                }
                                '<' | '>' => {
                                    // half spin 2nd param: max rotation degree (default 60)
                                    if let Some(p2) = parts.get(1) {
                                        if !p2.trim().is_empty() {
                                            state.spin_max_degree = Some(c_atof(p2) as f32);
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    p.laser_states[i] = Some(state);
                    p.last_laser_point_time[i] = map_time;
                }
            }

            p.last_map_time = map_time;
            let tp = &p.timing_points[p.curr_tp];
            let per_tick = (TICK_RESOLUTION as i64 * 4 * tp.numerator as i64 / tp.denominator as i64)
                / n_ticks as i64;
            p.current_tick += per_tick as u32;
        }
    }

    // ---- apply stops (after the scroll speed graph is constructed, like USC) ----
    let stops = std::mem::take(&mut p.stops);
    for (stop_begin, stop_end, is_overlapping) in stops {
        if is_overlapping {
            // USC legacy: overlapping stops subtract 1.0 (kept for chart compatibility)
            p.graphs.scroll_speed.range_add(stop_begin, stop_end, -1.0);
        } else {
            p.graphs.scroll_speed.range_set(stop_begin, stop_end, 0.0);
        }
    }

    // ---- chart end event ----
    let end_time = p.last_map_time + 2000;
    p.arena.push(ObjectState::Event(EventObj {
        time: end_time,
        key: EventKey::ChartEnd,
        value: EventValue::ChartEnd,
        inter_tick_index: 0,
        source_param: String::new(),
        block: 0,
        tick_in_block: 0,
    }));

    // ---- stable sort with USC comparator + resolve prev/next links ----
    let mut indexed: Vec<(u32, ObjectState)> =
        p.arena.into_iter().enumerate().map(|(i, o)| (i as u32, o)).collect();
    indexed.sort_by(|(_, a), (_, b)| ObjectState::cmp_usc(a, b));

    let mut arena_to_sorted: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    for (out_pos, (arena_idx, _)) in indexed.iter().enumerate() {
        arena_to_sorted.insert(*arena_idx, out_pos as u32);
    }

    let mut objects: Vec<ObjectState> = Vec::with_capacity(indexed.len());
    let mut object_links: Vec<(Option<u32>, Option<u32>)> = Vec::with_capacity(indexed.len());
    for (_, mut obj) in indexed {
        let (prev, next) = match &mut obj {
            ObjectState::Hold(h) => (h.prev.take(), h.next.take()),
            ObjectState::Laser(l) => (l.prev.take(), l.next.take()),
            _ => (None, None),
        };
        let prev = prev.and_then(|a| arena_to_sorted.get(&a).copied());
        let next = next.and_then(|a| arena_to_sorted.get(&a).copied());
        object_links.push((prev, next));
        objects.push(obj);
    }

    Ok(BeatmapData {
        settings,
        timing_points: p.timing_points,
        objects,
        object_links,
        graphs: p.graphs,
        center_split: p.center_split,
        lane_toggle_points: p.lane_toggle_points,
        sample_paths: p.sample_paths,
        switchable_paths: p.switchable_paths,
        custom_effects: p.custom_audio_effects,
        custom_filters: p.custom_audio_filters,
        cam_definitions: map.cam_defines.iter().map(|(_, c)| c.clone()).collect(),
        warnings: {
            let mut all_warnings = warnings;
            all_warnings.extend(p.warnings.drain(..));
            all_warnings
        },
        encoding: map.encoding,
        ver: map.setting("ver").cloned(),
        ver_compat: map.setting("ver_compat").cloned(),
    })
}

// ----------------------------------------------------------------------------------
// small helpers

fn current_tick_safe(p: &Proc) -> u32 {
    p.current_tick
}

fn push_event(
    arena: &mut Vec<ObjectState>,
    time: MapTime,
    key: EventKey,
    value: EventValue,
    inter_tick_index: u32,
    source_param: &str,
    block_idx: usize,
    tick_idx: usize,
) {
    arena.push(ObjectState::Event(EventObj {
        time,
        key,
        value,
        inter_tick_index,
        source_param: source_param.to_string(),
        block: block_idx as u32,
        tick_in_block: tick_idx as u32,
    }));
}

fn register_sample(paths: &mut Vec<String>, name: &str, out_index: &mut u8) {
    match paths.iter().position(|p| p == name) {
        Some(i) => *out_index = i as u8,
        None => {
            *out_index = paths.len() as u8;
            paths.push(name.to_string());
        }
    }
}

fn or_flag(base: TrackRollBehaviour, flag: TrackRollBehaviour) -> TrackRollBehaviour {
    TrackRollBehaviour(base.0 | flag.0)
}

/// defaultEffectParams map from m_ProcessKShootMap (defaults for the fx-l path)
fn default_effect_params(effect_type: &u16) -> &i16 {
    const DEFAULTS: [(u16, i16); 8] = [
        (EFFECT_BITCRUSH, 4),
        (EFFECT_GATE, 8),
        (EFFECT_RETRIGGER, 8),
        (EFFECT_PHASER, 2000),
        (EFFECT_FLANGER, 2000),
        (EFFECT_WOBBLE, 12),
        (EFFECT_SIDECHAIN, 8),
        (EFFECT_TAPESTOP, 50),
    ];
    DEFAULTS
        .iter()
        .find(|(t, _)| t == effect_type)
        .map(|(_, v)| v)
        .unwrap_or(&0)
}

fn apply_curve(
    graph: &mut LineGraph,
    map_time: MapTime,
    value: &str,
    block_idx: usize,
    tick_idx: usize,
    warnings: &mut Vec<String>,
) {
    match parse_curve(value) {
        Some((a, b)) => {
            if !graph.set_curve(map_time, a, b) {
                warnings.push(format!(
                    "curve option at block {} tick {} has no matching graph point",
                    block_idx, tick_idx
                ));
            }
        }
        None => warnings.push(format!("Invalid curve value \"{}\"", value)),
    }
}

fn parse_curve(value: &str) -> Option<(f64, f64)> {
    let (a, b) = value.split_once(';')?;
    let a = c_atof(a).clamp(0.0, 1.0);
    let b = c_atof(b).clamp(0.0, 1.0);
    Some((a, b))
}

fn parse_cam_invocation(value: &str) -> Result<(String, u32, f64), String> {
    let parts: Vec<&str> = value.split(';').collect();
    let name = parts.first().copied().unwrap_or("").trim().to_string();
    if name.is_empty() {
        return Err("missing camera pattern name".to_string());
    }
    let length = c_atol(parts.get(1).copied().unwrap_or("0")) as u32;
    let scale = if parts.len() > 2 { c_atof(parts[2]) } else { 1.0 };
    Ok((name, length, scale))
}

/// Parse a ksh version string to a comparable number: "200"→200, "1.67"→167, "2.00"→200.
/// None/-1 = unspecified (pre-ver charts).
fn ksh_version_number(ver: Option<&String>) -> i64 {
    match ver {
        Some(v) => {
            let v = v.trim();
            if let Some((maj, min)) = v.split_once('.') {
                let maj = c_atol(maj);
                let min_frac = c_atof(&format!("0.{}", min.trim_end_matches(|c: char| !c.is_ascii_digit()))) * 100.0;
                (maj * 100 + min_frac.round() as i64).max(0)
            } else {
                c_atol(v)
            }
        }
        None => -1,
    }
}
