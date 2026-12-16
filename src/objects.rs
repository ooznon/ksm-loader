// Port of USC Beatmap/include/Beatmap/BeatmapObjects.hpp (+ v2 payload extensions).
// MapTime = milliseconds from audio start (int32), matching USC.

pub type MapTime = i32;

/// tick resolution used by USC's KSH loader (ticks per quarter note)
pub const TICK_RESOLUTION: u32 = 240;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpinType {
    None = 0,
    Full = 1,
    Quarter = 2, // "half spin" in KSM v2 terms
    Bounce = 3,  // "swing" in KSM v2 terms
}

#[derive(Clone, Debug)]
pub struct SpinStruct {
    pub spin_type: SpinType,
    pub direction: f32,
    pub duration: u32,
    // swing ("bounce") params
    pub amplitude: u32, // scale
    pub frequency: u32, // repetitions
    pub decay: u32,     // decay order
    // v2 extras ("Not supported in KSM v1.xx")
    pub rotations: Option<u32>,  // full spin 2nd param (number of rotations, default 1)
    pub max_degree: Option<f32>, // half spin 2nd param (max rotation degree, default 60)
}

impl Default for SpinStruct {
    fn default() -> Self {
        SpinStruct {
            spin_type: SpinType::None,
            direction: 0.0,
            duration: 0,
            amplitude: 0,
            frequency: 0,
            decay: 0,
            rotations: None,
            max_degree: None,
        }
    }
}

pub mod laser_flags {
    pub const INSTANT: u8 = 0x1;
    pub const EXTENDED: u8 = 0x2;
    pub const SLAM_PROCESSED: u8 = 0x4;
}

#[derive(Clone, Debug)]
pub struct ButtonObj {
    pub time: MapTime,
    pub index: u8, // 0-3 BT, 4-5 FX
    pub has_sample: bool,
    pub sample_index: u8,
    pub sample_volume: f32,
    // provenance (for JSON output)
    pub block: u32,
    pub tick_in_block: u32,
}

#[derive(Clone, Debug)]
pub struct HoldObj {
    pub time: MapTime,
    pub index: u8,
    pub has_sample: bool,
    pub sample_index: u8,
    pub sample_volume: f32,
    pub duration: MapTime,
    pub effect_type: u16,
    pub effect_params: [i16; 2],
    pub prev: Option<u32>,
    pub next: Option<u32>,
    pub block: u32,
    pub tick_in_block: u32,
}

#[derive(Clone, Debug)]
pub struct LaserObj {
    pub time: MapTime,
    pub duration: MapTime,
    pub index: u8, // 0 left, 1 right
    pub flags: u8,
    pub points: [f32; 2],
    pub tick: u32, // absolute tick, for accuracy
    pub spin: SpinStruct,
    pub prev: Option<u32>,
    pub next: Option<u32>,
    pub block: u32,
    pub tick_in_block: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKey {
    SlamVolume,
    LaserEffectType,
    LaserEffectMix,
    TrackRollBehaviour,
    ChartEnd,
    // ---- v2 spec extensions (KSM 2.0) ----
    LaserSlamSound,  // chokkakuse
    CameraPattern,   // cam_slam_l / cam_slam_r / cam_play
    LaserCurve,      // laser_l_curve / laser_r_curve
}

#[derive(Clone, Debug)]
pub enum EventValue {
    Float(f32),
    Effect(u16),
    Roll(TrackRollBehaviour),
    ChartEnd,
    // v2 payloads
    SlamSound(String),
    Camera {
        name: String,
        length: u32,
        scale: f64,
        direction: i32, // -1 slam left, +1 slam right, 0 = cam_play
    },
    Curve {
        lane: u8,
        a: f64,
        b: f64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackRollBehaviour(pub u8);
#[allow(dead_code)]
impl TrackRollBehaviour {
    pub const ZERO: TrackRollBehaviour = TrackRollBehaviour(0);
    pub const NORMAL: TrackRollBehaviour = TrackRollBehaviour(0x1);
    pub const BIGGER: TrackRollBehaviour = TrackRollBehaviour(0x2);
    pub const BIGGEST: TrackRollBehaviour = TrackRollBehaviour(0x3);
    pub const MANUAL: TrackRollBehaviour = TrackRollBehaviour(0x4);
    pub const KEEP: TrackRollBehaviour = TrackRollBehaviour(0x8);
    pub fn contains(&self, other: TrackRollBehaviour) -> bool {
        self.0 & other.0 == other.0 && other.0 != 0
    }
}

#[derive(Clone, Debug)]
pub struct EventObj {
    pub time: MapTime,
    pub key: EventKey,
    pub value: EventValue,
    pub inter_tick_index: u32,
    pub source_param: String, // which ksh option produced this (JSON nicety)
    pub block: u32,
    pub tick_in_block: u32,
}

#[derive(Clone, Debug)]
pub enum ObjectState {
    Button(ButtonObj),
    Hold(HoldObj),
    Laser(LaserObj),
    Event(EventObj),
}

impl ObjectState {
    pub fn time(&self) -> MapTime {
        match self {
            ObjectState::Button(o) => o.time,
            ObjectState::Hold(o) => o.time,
            ObjectState::Laser(o) => o.time,
            ObjectState::Event(o) => o.time,
        }
    }
    pub fn set_time(&mut self, t: MapTime) {
        match self {
            ObjectState::Button(o) => o.time = t,
            ObjectState::Hold(o) => o.time = t,
            ObjectState::Laser(o) => o.time = t,
            ObjectState::Event(o) => o.time = t,
        }
    }
    pub fn type_name(&self) -> &'static str {
        match self {
            ObjectState::Button(_) => "button",
            ObjectState::Hold(_) => "hold",
            ObjectState::Laser(_) => "laser",
            ObjectState::Event(_) => "event",
        }
    }

    /// Faithful port of USC TObjectState<void>::SortArray comparator.
    pub fn cmp_usc(l: &ObjectState, r: &ObjectState) -> std::cmp::Ordering {
        if l.time() == r.time() {
            if let (ObjectState::Event(le), ObjectState::Event(re)) = (l, r) {
                return le.inter_tick_index.cmp(&re.inter_tick_index);
            }
            let ls = matches!(l, ObjectState::Laser(lo) if lo.flags & laser_flags::INSTANT != 0);
            let rs = matches!(r, ObjectState::Laser(ro) if ro.flags & laser_flags::INSTANT != 0);
            // C++: return ls > rs  (slams sort before non-slams, ties keep stable order)
            return (ls as u8).cmp(&(rs as u8)).reverse();
        }
        l.time().cmp(&r.time())
    }
}

#[derive(Clone, Debug)]
pub struct TimingPoint {
    pub time: MapTime,
    pub beat_duration: f64, // ms per 1/4 note = 60000 / BPM
    pub numerator: u8,
    pub denominator: u8,
    pub tickrate_offset: i8,
}

impl TimingPoint {
    pub fn bpm(&self) -> f64 {
        60000.0 / self.beat_duration
    }
    pub fn bar_duration(&self) -> f64 {
        self.beat_duration * 4.0 * (self.numerator as f64 / self.denominator as f64)
    }
}

#[derive(Clone, Debug)]
pub struct LaneHideTogglePoint {
    pub time: MapTime,
    pub duration: u32,
}

/// ms for a number of ticks at a given bpm / resolution (USC Math::MSFromTicks)
pub fn ms_from_ticks(ticks: f64, bpm: f64, resolution: f64) -> f64 {
    ticks * (60000.0 / bpm) / resolution
}
