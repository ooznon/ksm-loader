// Port of USC Beatmap AudioEffects.hpp/.cpp and the custom-effect parsing from BeatmapFromKSH.cpp.

// ---- EffectType ------------------------------------------------------------------
// USC enum: None=0 .. SwitchAudio, UserDefined0 = 0x40 and up.
pub const EFFECT_NONE: u16 = 0;
pub const EFFECT_RETRIGGER: u16 = 1;
pub const EFFECT_FLANGER: u16 = 2;
pub const EFFECT_PHASER: u16 = 3;
pub const EFFECT_GATE: u16 = 4;
pub const EFFECT_TAPESTOP: u16 = 5;
pub const EFFECT_BITCRUSH: u16 = 6;
pub const EFFECT_WOBBLE: u16 = 7;
pub const EFFECT_SIDECHAIN: u16 = 8;
pub const EFFECT_ECHO: u16 = 9;
pub const EFFECT_PANNING: u16 = 10;
pub const EFFECT_PITCHSHIFT: u16 = 11;
pub const EFFECT_LPF: u16 = 12;
pub const EFFECT_HPF: u16 = 13;
pub const EFFECT_PEAKING: u16 = 14;
pub const EFFECT_SWITCH_AUDIO: u16 = 15;
pub const EFFECT_USER_DEFINED0: u16 = 0x40;

pub fn builtin_effect_id(name: &str) -> Option<u16> {
    let id = match name {
        "None" => EFFECT_NONE,
        "Retrigger" => EFFECT_RETRIGGER,
        "Flanger" => EFFECT_FLANGER,
        "Phaser" => EFFECT_PHASER,
        "Gate" => EFFECT_GATE,
        "TapeStop" => EFFECT_TAPESTOP,
        "BitCrusher" | "Bitcrush" => EFFECT_BITCRUSH,
        "Wobble" => EFFECT_WOBBLE,
        "SideChain" => EFFECT_SIDECHAIN,
        "Echo" => EFFECT_ECHO,
        "Panning" => EFFECT_PANNING,
        "PitchShift" => EFFECT_PITCHSHIFT,
        "LPF" => EFFECT_LPF,
        "HPF" => EFFECT_HPF,
        "PEAK" => EFFECT_PEAKING,
        "SwitchAudio" => EFFECT_SWITCH_AUDIO,
        _ => return None,
    };
    Some(id)
}

pub fn builtin_effect_name(id: u16) -> Option<&'static str> {
    let name = match id {
        EFFECT_NONE => "None",
        EFFECT_RETRIGGER => "Retrigger",
        EFFECT_FLANGER => "Flanger",
        EFFECT_PHASER => "Phaser",
        EFFECT_GATE => "Gate",
        EFFECT_TAPESTOP => "TapeStop",
        EFFECT_BITCRUSH => "Bitcrush",
        EFFECT_WOBBLE => "Wobble",
        EFFECT_SIDECHAIN => "SideChain",
        EFFECT_ECHO => "Echo",
        EFFECT_PANNING => "Panning",
        EFFECT_PITCHSHIFT => "PitchShift",
        EFFECT_LPF => "LPF",
        EFFECT_HPF => "HPF",
        EFFECT_PEAKING => "PEAK",
        EFFECT_SWITCH_AUDIO => "SwitchAudio",
        _ => return None,
    };
    Some(name)
}

// ---- EffectDuration ---------------------------------------------------------------
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DurationVal {
    /// relative to whole note duration (1/4, 0.5, ...)
    Rate(f32),
    /// absolute milliseconds
    Time(i32),
}

impl Default for DurationVal {
    fn default() -> Self {
        DurationVal::Rate(0.0)
    }
}

impl DurationVal {
    pub fn absolute(&self, whole_note_duration_ms: f64) -> f64 {
        match self {
            DurationVal::Time(ms) => *ms as f64,
            DurationVal::Rate(r) => *r as f64 * whole_note_duration_ms,
        }
    }
}

// ---- EffectParam ------------------------------------------------------------------
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EaseKind {
    Linear,
    EaseInExpo,
    EaseOutCubic,
}

#[derive(Clone, Debug)]
pub struct EffectParam<T> {
    pub values: [T; 2],
    pub is_range: bool,
    pub ease: EaseKind,
}

impl<T: Copy + Default> Default for EffectParam<T> {
    fn default() -> Self {
        EffectParam { values: [T::default(), T::default()], is_range: false, ease: EaseKind::Linear }
    }
}

impl<T: Copy> EffectParam<T> {
    pub fn single(value: T) -> Self {
        EffectParam { values: [value, value], is_range: false, ease: EaseKind::Linear }
    }
    pub fn range(a: T, b: T, ease: EaseKind) -> Self {
        EffectParam { values: [a, b], is_range: true, ease }
    }
    pub fn sample(&self, t: f32) -> T {
        let _ = t; // ranges are kept raw for the JSON dump; playback sampling is out of scope
        self.values[0]
    }
}

impl EffectParam<f32> {
    pub fn single_f(value: f32) -> Self {
        Self::single(value)
    }
}

// ---- AudioEffect -------------------------------------------------------------------
#[derive(Clone, Debug, Default)]
pub struct AudioEffect {
    pub effect_type: u16,
    pub duration: EffectParam<DurationVal>,
    pub mix: EffectParam<f32>,
    // union members (all kept; only the ones relevant to `effect_type` are meaningful)
    pub retrigger_gate: Option<EffectParam<f32>>,
    pub retrigger_reset: Option<EffectParam<DurationVal>>,
    pub gate_gate: Option<EffectParam<f32>>,
    pub flanger_offset: Option<EffectParam<i32>>,
    pub flanger_depth: Option<EffectParam<i32>>,
    pub flanger_feedback: Option<EffectParam<f32>>,
    pub flanger_stereo_width: Option<EffectParam<f32>>,
    pub flanger_volume: Option<EffectParam<f32>>,
    pub phaser_stage: Option<EffectParam<i32>>,
    pub phaser_min: Option<EffectParam<f32>>,
    pub phaser_max: Option<EffectParam<f32>>,
    pub phaser_q: Option<EffectParam<f32>>,
    pub phaser_feedback: Option<EffectParam<f32>>,
    pub phaser_stereo_width: Option<EffectParam<f32>>,
    pub phaser_hi_cut_gain: Option<EffectParam<f32>>,
    pub bitcrusher_reduction: Option<EffectParam<i32>>,
    pub wobble_max: Option<EffectParam<f32>>,
    pub wobble_min: Option<EffectParam<f32>>,
    pub wobble_q: Option<EffectParam<f32>>,
    pub sidechain_attack: Option<EffectParam<DurationVal>>,
    pub sidechain_hold: Option<EffectParam<DurationVal>>,
    pub sidechain_release: Option<EffectParam<DurationVal>>,
    pub sidechain_ratio: Option<EffectParam<f32>>,
    pub echo_feedback: Option<EffectParam<f32>>,
    pub panning_panning: Option<EffectParam<f32>>,
    pub pitchshift_amount: Option<EffectParam<f32>>,
    pub lpf_q: Option<EffectParam<f32>>,
    pub lpf_freq: Option<EffectParam<f32>>,
    pub hpf_q: Option<EffectParam<f32>>,
    pub hpf_freq: Option<EffectParam<f32>>,
    pub peaking_gain: Option<EffectParam<f32>>,
    pub peaking_q: Option<EffectParam<f32>>,
    pub peaking_freq: Option<EffectParam<f32>>,
    pub switchaudio_index: Option<EffectParam<i32>>,
}

/// USC AudioEffects.cpp CreateDefault
pub fn default_effect(effect_type: u16) -> AudioEffect {
    let mut ret = AudioEffect::default();
    ret.effect_type = effect_type;
    ret.duration = EffectParam::single(DurationVal::Rate(0.25)); // 1/4
    ret.mix = EffectParam::single_f(1.0);

    let laser_easing = EaseKind::EaseInExpo;
    let lpf_easing = EaseKind::EaseOutCubic;

    match effect_type {
        EFFECT_PEAKING => {
            ret.peaking_freq = Some(EffectParam::range(80.0, 8000.0, laser_easing));
            ret.peaking_q = Some(EffectParam::range(1.0, 0.8, EaseKind::Linear));
            ret.peaking_gain = Some(EffectParam::single_f(20.0));
        }
        EFFECT_LPF => {
            ret.lpf_freq = Some(EffectParam::range(10000.0, 700.0, lpf_easing));
            ret.lpf_q = Some(EffectParam::range(7.0, 10.0, EaseKind::Linear));
        }
        EFFECT_HPF => {
            ret.hpf_freq = Some(EffectParam::range(80.0, 2000.0, laser_easing));
            ret.hpf_q = Some(EffectParam::range(10.0, 5.0, EaseKind::Linear));
        }
        EFFECT_BITCRUSH => {
            ret.bitcrusher_reduction = Some(EffectParam::range(0, 45, EaseKind::Linear));
        }
        EFFECT_GATE => {
            ret.mix = EffectParam::single_f(0.9);
            ret.gate_gate = Some(EffectParam::single_f(0.5));
        }
        EFFECT_RETRIGGER => {
            ret.retrigger_gate = Some(EffectParam::single_f(0.7));
            ret.retrigger_reset = Some(EffectParam::single(DurationVal::Rate(0.5)));
        }
        EFFECT_ECHO => {
            ret.echo_feedback = Some(EffectParam::single_f(0.60));
        }
        EFFECT_PANNING => {
            ret.panning_panning = Some(EffectParam::single_f(0.0));
        }
        EFFECT_TAPESTOP => {}
        EFFECT_PHASER => {
            ret.duration = EffectParam::single(DurationVal::Rate(0.5));
            ret.mix = EffectParam::single_f(0.5);
            ret.phaser_stage = Some(EffectParam::single(6));
            ret.phaser_min = Some(EffectParam::single_f(1500.0));
            ret.phaser_max = Some(EffectParam::single_f(20000.0));
            ret.phaser_q = Some(EffectParam::single_f(0.707));
            ret.phaser_feedback = Some(EffectParam::single_f(0.35));
            ret.phaser_stereo_width = Some(EffectParam::single_f(0.75));
            ret.phaser_hi_cut_gain = Some(EffectParam::single_f(-8.0));
        }
        EFFECT_WOBBLE => {
            ret.duration = EffectParam::single(DurationVal::Rate(1.0 / 12.0));
            ret.mix = EffectParam::single_f(0.8);
            ret.wobble_max = Some(EffectParam::single_f(20000.0));
            ret.wobble_min = Some(EffectParam::single_f(500.0));
            ret.wobble_q = Some(EffectParam::single_f(1.414));
        }
        EFFECT_SIDECHAIN => {
            ret.duration = EffectParam::single(DurationVal::Rate(0.25));
            ret.sidechain_attack = Some(EffectParam::single(DurationVal::Time(10)));
            ret.sidechain_hold = Some(EffectParam::single(DurationVal::Time(50)));
            ret.sidechain_release = Some(EffectParam::single(DurationVal::Rate(1.0 / 16.0)));
            ret.sidechain_ratio = Some(EffectParam::single_f(5.0));
        }
        EFFECT_FLANGER => {
            ret.duration = EffectParam::single(DurationVal::Rate(2.0));
            ret.mix = EffectParam::single_f(0.8);
            ret.flanger_offset = Some(EffectParam::single(30));
            ret.flanger_depth = Some(EffectParam::single(45));
            ret.flanger_feedback = Some(EffectParam::single_f(0.6));
            ret.flanger_stereo_width = Some(EffectParam::single_f(0.0));
            ret.flanger_volume = Some(EffectParam::single_f(0.75));
        }
        EFFECT_SWITCH_AUDIO => {
            ret.switchaudio_index = Some(EffectParam::single(-1));
        }
        _ => {}
    }
    ret
}

/// USC AudioEffect::SetDefaultEffectParams
pub fn set_default_effect_params(effect: &AudioEffect, params: &mut [i16; 2]) {
    match effect.effect_type {
        EFFECT_BITCRUSH => {
            if let Some(red) = &effect.bitcrusher_reduction {
                // Sample(1) on a range yields values[1]
                params[0] = if red.is_range { red.values[1] as i16 } else { red.values[0] as i16 };
            }
        }
        EFFECT_FLANGER => {
            if let Some(depth) = &effect.flanger_depth {
                params[0] = if depth.is_range { depth.values[1] as i16 } else { depth.values[0] as i16 };
            }
            if let Some(offset) = &effect.flanger_offset {
                params[1] = if offset.is_range { offset.values[1] as i16 } else { offset.values[0] as i16 };
            }
        }
        _ => {}
    }
}

/// EffectTypeMap from BeatmapFromKSH.cpp — maps names to EffectType ids,
/// assigning UserDefined0+ ids to unknown names.
#[derive(Default)]
pub struct EffectTypeMap {
    map: Vec<(String, u16)>,
    next_user_defined: u16,
}

impl EffectTypeMap {
    pub fn new() -> Self {
        let mut m = EffectTypeMap { map: Vec::new(), next_user_defined: EFFECT_USER_DEFINED0 };
        // Add common effect types (USC ctor)
        for name in [
            "None", "Retrigger", "Flanger", "Phaser", "Gate", "TapeStop", "BitCrusher", "Wobble",
            "SideChain", "Echo", "Panning", "PitchShift", "LPF", "HPF", "PEAK", "SwitchAudio",
        ] {
            m.map.push((name.to_string(), builtin_effect_id(name).unwrap()));
        }
        m
    }

    /// Only checks if a mapping exists and returns this, or None
    pub fn find(&self, name: &str) -> Option<u16> {
        self.map.iter().find(|(k, _)| k == name).map(|(_, v)| *v)
    }

    /// Adds or returns the enum value mapping to this effect
    pub fn find_or_add(&mut self, name: &str) -> u16 {
        if let Some(id) = self.find(name) {
            return id;
        }
        let id = self.next_user_defined;
        self.next_user_defined += 1;
        self.map.push((name.to_string(), id));
        id
    }

    /// Reverse lookup: user-defined name for an id (falls back to builtin name)
    pub fn name_of(&self, id: u16) -> String {
        if let Some((name, _)) = self.map.iter().find(|(_, v)| *v == id) {
            if builtin_effect_name(id).is_some() && builtin_effect_id(name) == Some(id) {
                return name.clone();
            }
            // Prefer the user-defined name when the id is >= user-defined range
            if id >= EFFECT_USER_DEFINED0 {
                return name.clone();
            }
        }
        builtin_effect_name(id).unwrap_or("Unknown").to_string()
    }
}
