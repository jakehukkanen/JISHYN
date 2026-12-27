use jishyn_dsp::shynkick::*;
use jishyn_ui::fx_rack::params::*;
use nih_plug::prelude::*;
use std::{path::PathBuf, sync::Mutex};

#[derive(Enum, Clone, Copy, Debug, PartialEq)]
pub enum OversampleParam {
    #[name = "1x"]
    X1,
    #[name = "2x"]
    X2,
    #[name = "4x"]
    X4,
    #[name = "8x"]
    X8,
}
#[derive(Enum, Clone, Copy, Debug, PartialEq)]
pub enum LoopPreviewParam {
    Off,
    #[name = "1/4"]
    Quarter,
    #[name = "2&4"]
    TwoAndFour,
}
#[derive(Enum, Clone, Copy, Debug, PartialEq)]
pub enum LayerKindParam {
    Off,
    Osc,
    NoiseClap,
    Sampler,
}
impl From<LayerKindParam> for LayerKind {
    fn from(value: LayerKindParam) -> Self {
        match value {
            LayerKindParam::Off => Self::Off,
            LayerKindParam::Osc => Self::Osc,
            LayerKindParam::NoiseClap => Self::NoiseClap,
            LayerKindParam::Sampler => Self::Sampler,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq)]
pub enum LayerBusDestParam {
    BusA,
    BusB,
    BusC,
    Direct,
}
impl From<LayerBusDestParam> for LayerBusDest {
    fn from(value: LayerBusDestParam) -> Self {
        match value {
            LayerBusDestParam::BusA => Self::BusA,
            LayerBusDestParam::BusB => Self::BusB,
            LayerBusDestParam::BusC => Self::BusC,
            LayerBusDestParam::Direct => Self::Direct,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq)]
pub enum OscModeParam {
    Sine,
    Harmonic,
    Triangle,
    Saw,
    FmPair,
}
impl From<OscModeParam> for OscMode {
    fn from(value: OscModeParam) -> Self {
        match value {
            OscModeParam::Sine => Self::Sine,
            OscModeParam::Harmonic => Self::Harmonic,
            OscModeParam::Triangle => Self::Triangle,
            OscModeParam::Saw => Self::Saw,
            OscModeParam::FmPair => Self::FmPair,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq)]
pub enum NoiseClapModeParam {
    Noise,
    Clap,
}
impl From<NoiseClapModeParam> for NoiseClapMode {
    fn from(value: NoiseClapModeParam) -> Self {
        match value {
            NoiseClapModeParam::Noise => Self::Noise,
            NoiseClapModeParam::Clap => Self::Clap,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq)]
pub enum NoiseColorParam {
    White,
    Pink,
    Brown,
    Velvet,
    Crackle,
}
impl From<NoiseColorParam> for NoiseColor {
    fn from(value: NoiseColorParam) -> Self {
        match value {
            NoiseColorParam::White => Self::White,
            NoiseColorParam::Pink => Self::Pink,
            NoiseColorParam::Brown => Self::Brown,
            NoiseColorParam::Velvet => Self::Velvet,
            NoiseColorParam::Crackle => Self::Crackle,
        }
    }
}
#[derive(Enum, Clone, Copy, Debug, PartialEq)]
pub enum DrumFilterModeParam {
    Bypass,
    LP12,
    LP24,
    HP12,
    HP24,
    BP12,
    Notch,
}
impl From<DrumFilterModeParam> for DrumFilterMode {
    fn from(value: DrumFilterModeParam) -> Self {
        match value {
            DrumFilterModeParam::Bypass => Self::Bypass,
            DrumFilterModeParam::LP12 => Self::LP12,
            DrumFilterModeParam::LP24 => Self::LP24,
            DrumFilterModeParam::HP12 => Self::HP12,
            DrumFilterModeParam::HP24 => Self::HP24,
            DrumFilterModeParam::BP12 => Self::BP12,
            DrumFilterModeParam::Notch => Self::Notch,
        }
    }
}
#[derive(Clone, Copy)]
enum Unit {
    Db,
    Pan,
    Percent,
    Tilt,
    Degrees,
    Semitones,
    Cents,
    Ratio,
    Index,
    Ms,
    Fade,
    Offset,
    Hz,
}
pub(crate) fn frequency(v: f32) -> String {
    if v < 1000. {
        format!("{v:.0} Hz")
    } else if v < 10000. {
        format!("{:.2} kHz", v / 1000.)
    } else {
        format!("{:.1} kHz", v / 1000.)
    }
}
impl Unit {
    fn format(self, v: f32) -> String {
        use Unit::*;
        let scale = match self {
            Percent | Tilt | Ratio | Pan => 100.,
            Db | Index | Ms | Fade | Offset => 10.,
            _ => 1.,
        };
        let v = if (v * scale).round_ties_even() == 0. {
            0.
        } else {
            v
        };
        match self {
            Db => format!("{v:+.1} dB"),
            Pan if v.abs() < 0.005 => "C".into(),
            Pan => format!(
                "{}{}",
                (v.abs() * 100.).round(),
                if v < 0. { "L" } else { "R" }
            ),
            Percent => format!("{:.0}%", 100. * v),
            Tilt => format!("{:+.0}%", 100. * v),
            Degrees => format!("{v:.0}°"),
            Semitones => format!("{v:+.0} st"),
            Cents => format!("{v:+.0} ct"),
            Ratio => format!("{v:.2}"),
            Index => format!("{v:.1}"),
            Ms if v >= 10. => format!("{v:.0} ms"),
            Ms | Fade => format!("{v:.1} ms"),
            Offset => format!("{v:+.1} ms"),
            Hz => frequency(v),
        }
    }
    fn parse(self, s: &str) -> Option<f32> {
        use Unit::*;
        let s = s.trim().to_ascii_lowercase();
        let (suffix, factor) = match self {
            Pan if s == "c" => return Some(0.),
            Pan if s.ends_with('l') => ("l", -0.01),
            Pan => ("r", 0.01),
            Percent | Tilt => ("%", 0.01),
            Db => ("db", 1.),
            Degrees => ("°", 1.),
            Semitones => ("st", 1.),
            Cents => ("ct", 1.),
            Ms | Fade | Offset => ("ms", 1.),
            Hz if s.ends_with("khz") => ("khz", 1000.),
            Hz => ("hz", 1.),
            Ratio | Index => ("", 1.),
        };
        let value = s
            .strip_suffix(suffix)
            .unwrap_or(&s)
            .trim()
            .parse::<f32>()
            .ok()?
            * factor;
        value.is_finite().then_some(value)
    }
}
fn float(unit: Unit, name: &str, value: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, value, FloatRange::Linear { min, max })
        .with_value_to_string(std::sync::Arc::new(move |v| unit.format(v)))
        .with_string_to_value(std::sync::Arc::new(move |s| unit.parse(s)))
}
#[derive(Params)]
pub struct LayerPluginParams {
    #[id = "kind"]
    pub kind: EnumParam<LayerKindParam>,
    #[id = "mute"]
    pub mute: BoolParam,
    #[id = "solo"]
    pub solo: BoolParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "pan"]
    pub pan: FloatParam,
    #[id = "bus"]
    pub bus: EnumParam<LayerBusDestParam>,
    #[id = "osc_mode"]
    pub osc_mode: EnumParam<OscModeParam>,
    #[id = "harm"]
    pub harm: FloatParam,
    #[id = "harm_tilt"]
    pub harm_tilt: FloatParam,
    #[id = "phase"]
    pub phase: FloatParam,
    #[id = "tune_st"]
    pub tune_st: FloatParam,
    #[id = "fine_ct"]
    pub fine_ct: FloatParam,
    #[id = "fm_ratio"]
    pub fm_ratio: FloatParam,
    #[id = "fm_idx"]
    pub fm_idx: FloatParam,
    #[id = "nc_mode"]
    pub nc_mode: EnumParam<NoiseClapModeParam>,
    #[id = "noise_col"]
    pub noise_col: EnumParam<NoiseColorParam>,
    #[id = "clap_spr"]
    pub clap_spr: FloatParam,
    #[id = "clap_jit"]
    pub clap_jit: FloatParam,
    #[id = "clap_dec"]
    pub clap_dec: FloatParam,
    #[id = "humanize"]
    pub humanize: FloatParam,
    #[id = "smp_start"]
    pub smp_start: FloatParam,
    #[id = "smp_end"]
    pub smp_end: FloatParam,
    #[id = "smp_fi"]
    pub smp_fi: FloatParam,
    #[id = "smp_fo"]
    pub smp_fo: FloatParam,
    #[id = "smp_off"]
    pub smp_off: FloatParam,
    #[id = "smp_inv"]
    pub smp_inv: BoolParam,
    #[id = "smp_hp"]
    pub smp_hp: FloatParam,
    #[id = "smp_lp"]
    pub smp_lp: FloatParam,
    #[id = "smp_tilt"]
    pub smp_tilt: FloatParam,
    #[id = "flt_mode"]
    pub flt_mode: EnumParam<DrumFilterModeParam>,
    #[id = "flt_res"]
    pub flt_res: FloatParam,
    #[id = "pitch_en"]
    pub pitch_en: BoolParam,
    #[id = "pitch_link"]
    pub pitch_link: BoolParam,
    #[id = "clap_taps"]
    pub clap_taps: IntParam,
}
impl LayerPluginParams {
    fn new(kind: LayerKindParam) -> Self {
        Self {
            kind: EnumParam::new("Layer", kind),
            mute: BoolParam::new("Mute", false),
            solo: BoolParam::new("Solo", false),
            gain: float(Unit::Db, "Gain", 0., -48., 12.),
            pan: float(Unit::Pan, "Pan", 0., -1., 1.),
            bus: EnumParam::new("Bus", LayerBusDestParam::BusA),
            osc_mode: EnumParam::new("Oscillator", OscModeParam::Sine),
            harm: float(Unit::Percent, "Harmonics", 0., 0., 1.),
            harm_tilt: float(Unit::Tilt, "Harmonic tilt", 0., -1., 1.),
            phase: float(Unit::Degrees, "Phase", 0., 0., 360.),
            tune_st: float(Unit::Semitones, "Semitones", 0., -48., 48.),
            fine_ct: float(Unit::Cents, "Cents", 0., -100., 100.),
            fm_ratio: float(Unit::Ratio, "FM ratio", 1., 0.25, 16.),
            fm_idx: float(Unit::Index, "FM index", 0., 0., 10.),
            nc_mode: EnumParam::new("Noise mode", NoiseClapModeParam::Noise),
            noise_col: EnumParam::new("Noise color", NoiseColorParam::White),
            clap_spr: float(Unit::Ms, "Spread", 14., 2., 40.),
            clap_jit: float(Unit::Percent, "Jitter", 0., 0., 1.),
            clap_dec: float(Unit::Ms, "Decay", 100., 20., 800.),
            humanize: float(Unit::Percent, "Humanize", 0., 0., 1.),
            smp_start: float(Unit::Percent, "Start", 0., 0., 1.),
            smp_end: float(Unit::Percent, "End", 1., 0., 1.),
            smp_fi: float(Unit::Fade, "Fade in", 0., 0., 20.),
            smp_fo: float(Unit::Fade, "Fade out", 0., 0., 50.),
            smp_off: float(Unit::Offset, "Offset ms", 0., -50., 100.),
            smp_inv: BoolParam::new("Invert", false),
            smp_hp: float(Unit::Hz, "High pass", 20., 20., 2000.),
            smp_lp: float(Unit::Hz, "Low pass", 20000., 1000., 20000.),
            smp_tilt: float(Unit::Db, "Tilt", 0., -12., 12.),
            flt_mode: EnumParam::new("Filter", DrumFilterModeParam::Bypass),
            flt_res: float(Unit::Percent, "Resonance", 0., 0., 1.),
            pitch_en: BoolParam::new("Pitch", kind == LayerKindParam::Osc),
            pitch_link: BoolParam::new("Link pitch", false),
            clap_taps: IntParam::new("Taps", 4, IntRange::Linear { min: 1, max: 6 }),
        }
    }
    fn snapshot(&self, solo: bool, keytrack: bool, root_midi: u8) -> ShynkickLayerParams {
        let kind = self.kind.value().into();
        let gain = if self.mute.value() || (solo && !self.solo.value()) {
            0.
        } else {
            util::db_to_gain(self.gain.value())
        };
        let pan = self.pan.value();
        ShynkickLayerParams {
            kind,
            channel_gain: [gain * (1. - pan.max(0.)), gain * (1. + pan.min(0.))],
            bus: self.bus.value().into(),
            keytrack,
            root_midi,
            pitch_enabled: self.pitch_en.value(),
            link_to_layer0: self.pitch_link.value(),
            osc_mode: self.osc_mode.value().into(),
            harm_amount: self.harm.value(),
            harm_tilt: self.harm_tilt.value(),
            phase_deg: self.phase.value(),
            tune_st: self.tune_st.value(),
            fine_cents: self.fine_ct.value(),
            fm_ratio: self.fm_ratio.value(),
            fm_index: self.fm_idx.value(),
            noise_mode: self.nc_mode.value().into(),
            color: self.noise_col.value().into(),
            taps: self.clap_taps.value() as u8,
            spread_ms: self.clap_spr.value(),
            jitter: self.clap_jit.value(),
            tail_decay_ms: self.clap_dec.value(),
            humanize: self.humanize.value(),
            filter: self.flt_mode.value().into(),
            resonance: self.flt_res.value(),
            sampler: SamplerParams {
                start_norm: self.smp_start.value(),
                end_norm: self.smp_end.value(),
                fade_in_ms: self.smp_fi.value(),
                fade_out_ms: self.smp_fo.value(),
                offset_ms: self.smp_off.value(),
                phase_invert: self.smp_inv.value(),
                hp_hz: self.smp_hp.value(),
                lp_hz: self.smp_lp.value(),
                tilt_db: self.smp_tilt.value(),
                humanize: self.humanize.value(),
                ..Default::default()
            },
            ..ShynkickLayerParams::new(kind)
        }
    }
}
#[derive(Params)]
pub struct LaneRoutingParams {
    #[nested(id_prefix = "bus_a", group = "Bus A FX")]
    pub bus_a: Box<FxBusPluginParams>,
    #[nested(id_prefix = "bus_b", group = "Bus B FX")]
    pub bus_b: Box<FxBusPluginParams>,
    #[nested(id_prefix = "bus_c", group = "Bus C FX")]
    pub bus_c: Box<FxBusPluginParams>,
    #[id = "fx_topo"]
    pub fx_topo: EnumParam<FxBusTopologyParam>,
}
impl Default for LaneRoutingParams {
    fn default() -> Self {
        Self {
            bus_a: Box::new(FxBusPluginParams {
                enabled: BoolParam::new("Bus A Enabled", true),
                muted: BoolParam::new("Bus A Mute", false),
                level: fx_level_param("Bus A Level"),
                pan: bipolar_percentage_param("Bus A Pan", 0.),
                slots: std::array::from_fn(|i| Box::new(FxSlotPluginParams::new_slot(i))),
            }),
            bus_b: Box::new(FxBusPluginParams::new_bus_b()),
            bus_c: Box::new(FxBusPluginParams::new_bus_c()),
            fx_topo: EnumParam::new("Routing", FxBusTopologyParam::Parallel),
        }
    }
}
impl LaneRoutingParams {
    pub fn rack_order(&self) -> [&FxBusPluginParams; 3] {
        [&self.bus_a, &self.bus_b, &self.bus_c]
    }
}
#[derive(Params)]
pub struct ShynkickParams {
    pub rate: std::sync::atomic::AtomicU32,
    #[persist = "fx_order"]
    pub order: PersistedArcSwap<jishyn_dsp::FxRackOrder>,
    #[persist = "fx_curve_bank"]
    pub fx_curve_bank: PersistedArcSwap<jishyn_dsp::FxCurveBank>,
    #[persist = "fx_eq_bank"]
    pub fx_eq_bank: PersistedArcSwap<jishyn_dsp::FxEqBank>,
    #[persist = "fx_ir"]
    pub ir: Mutex<std::collections::BTreeMap<String, String>>,
    #[id = "len_ms"]
    pub len_ms: FloatParam,
    #[id = "keytrack"]
    pub keytrack: BoolParam,
    #[id = "os"]
    pub os: EnumParam<OversampleParam>,
    #[id = "out_gain"]
    pub out_gain: FloatParam,
    #[id = "loop_mode"]
    pub loop_mode: EnumParam<LoopPreviewParam>,
    #[id = "sub_snap"]
    pub sub_snap: BoolParam,
    #[id = "audition_vel"]
    pub audition_vel: FloatParam,
    #[id = "root_midi"]
    pub root_midi: IntParam,
    #[nested(id_prefix = "l0", group = "Layer 1")]
    pub l0: LayerPluginParams,
    #[nested(id_prefix = "l1", group = "Layer 2")]
    pub l1: LayerPluginParams,
    #[nested(id_prefix = "l2", group = "Layer 3")]
    pub l2: LayerPluginParams,
    #[nested(id_prefix = "l3", group = "Layer 4")]
    pub l3: LayerPluginParams,
    #[nested(id_prefix = "l4", group = "Layer 5")]
    pub l4: LayerPluginParams,
    #[nested(id_prefix = "l5", group = "Layer 6")]
    pub l5: LayerPluginParams,
    #[nested]
    pub routing: LaneRoutingParams,
    #[persist = "preset-name"]
    pub preset_name: Mutex<String>,
    #[persist = "embedded-wav"]
    pub embedded: Mutex<[Option<std::sync::Arc<String>>; 6]>,
    #[persist = "sample-paths"]
    pub sample_paths: Mutex<[PathBuf; 6]>,
    #[persist = "mseg-bank"]
    pub mseg_bank: CurveBank,
}
impl Default for ShynkickParams {
    fn default() -> Self {
        Self::with_live_os(2)
    }
}
impl ShynkickParams {
    pub fn with_live_os(factor: usize) -> Self {
        Self {
            audition_vel: float(Unit::Percent, "Audition velocity", 1., 0.01, 1.),
            rate: std::sync::atomic::AtomicU32::new(44100f32.to_bits()),
            order: Default::default(),
            fx_curve_bank: Default::default(),
            fx_eq_bank: Default::default(),
            ir: Default::default(),
            len_ms: float(Unit::Ms, "Length ms", 420., 20., 4000.),
            keytrack: BoolParam::new("Keytrack", false),
            os: EnumParam::new(
                "Oversampling",
                OversampleParam::from_index(factor.trailing_zeros() as usize),
            ),
            out_gain: float(Unit::Db, "Output dB", 0., -24., 12.),
            loop_mode: EnumParam::new("Loop", LoopPreviewParam::Off),
            sub_snap: BoolParam::new("Snap to zero", false),
            root_midi: IntParam::new("Root", 36, IntRange::Linear { min: 0, max: 127 })
                .with_value_to_string(formatters::v2s_i32_note_formatter())
                .with_string_to_value(formatters::s2v_i32_note_formatter()),
            l0: LayerPluginParams::new(LayerKindParam::Osc),
            l1: LayerPluginParams::new(LayerKindParam::Sampler),
            l2: LayerPluginParams::new(LayerKindParam::Off),
            l3: LayerPluginParams::new(LayerKindParam::Off),
            l4: LayerPluginParams::new(LayerKindParam::Off),
            l5: LayerPluginParams::new(LayerKindParam::Off),
            routing: Default::default(),
            sample_paths: Default::default(),
            preset_name: Mutex::new(crate::presets::NAMES[0].into()),
            embedded: Default::default(),
            mseg_bank: Default::default(),
        }
    }
}
impl ShynkickParams {
    pub fn layers(&self) -> [&LayerPluginParams; 6] {
        [&self.l0, &self.l1, &self.l2, &self.l3, &self.l4, &self.l5]
    }
    pub fn snapshot(&self) -> ShynkickProcessParams {
        let layers = self.layers();
        let solo = layers.iter().any(|l| l.solo.value());
        let keytrack = self.keytrack.value();
        let root = self.root_midi.value() as u8;
        let layers = layers.map(|l| l.snapshot(solo, keytrack, root));
        ShynkickProcessParams {
            global_len_ms: self.len_ms.value(),
            layers,
        }
    }
}

/// Lock-free `FxRackOrder` wrapper matching JISHYN's `PersistedArcSwap<FxRackOrder>`,
/// retiring displaced snapshots off the audio thread so `process()` never touches a
/// `std::sync::Mutex` (which lazily allocates 64 bytes on macOS on first lock) or drops heap data.
pub struct PersistedArcSwap<T> {
    pub(crate) current: arc_swap::ArcSwap<T>,
    retired: Mutex<Vec<std::sync::Arc<T>>>,
}
impl<T: Default> Default for PersistedArcSwap<T> {
    fn default() -> Self {
        Self {
            current: arc_swap::ArcSwap::from_pointee(Default::default()),
            retired: Mutex::new(Vec::new()),
        }
    }
}
impl<T: Clone> PersistedArcSwap<T> {
    #[inline]
    pub fn snapshot(&self) -> T {
        (**self.current.load()).clone()
    }
    pub fn store(&self, order: T) {
        let prev = self.current.swap(std::sync::Arc::new(order));
        let mut retired = self.retired.lock().unwrap();
        retired.push(prev);
        retired.retain(|o| std::sync::Arc::strong_count(o) > 1);
    }
}
impl<'a, T: Clone + Send + Sync + serde::Serialize + serde::de::DeserializeOwned + 'static>
    nih_plug::params::persist::PersistentField<'a, T> for PersistedArcSwap<T>
{
    fn set(&self, order: T) {
        self.store(order);
    }
    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&T) -> R,
    {
        let guard = self.current.load();
        f(&guard)
    }
}

// Each layer stores pitch, amplitude and cutoff nodes as [time_ms, value, tension].
pub(crate) type Curves = [[Vec<[f32; 3]>; 3]; 6];
pub struct CurveBank {
    writer: Mutex<MsegPublisher>,
    pub reader: MsegReader,
}
impl CurveBank {
    pub(crate) fn edit(&self, edit: impl FnOnce(&mut ShynkickMsegBank)) {
        let mut writer = self.writer.lock().unwrap();
        let mut bank = self.reader.snapshot();
        edit(&mut bank);
        writer.publish(bank);
    }
}
impl Default for CurveBank {
    fn default() -> Self {
        let (writer, reader) = MsegPublisher::new(Default::default());
        Self {
            writer: Mutex::new(writer),
            reader,
        }
    }
}
impl<'a> nih_plug::params::persist::PersistentField<'a, Curves> for CurveBank {
    fn set(&self, data: Curves) {
        let layers = data.map(|curves| {
            let [pitch, amp, cutoff] = curves.map(|nodes| {
                let nodes: Vec<_> = nodes
                    .into_iter()
                    .take(MAX_SHYNKICK_MSEG_NODES)
                    .map(|[time_ms, value, tension]| DrumMsegNode {
                        time_ms,
                        value,
                        tension,
                    })
                    .collect();
                DrumMsegCurve::new(&nodes, 4000.)
            });
            LayerMsegSet { pitch, amp, cutoff }
        });
        self.writer
            .lock()
            .unwrap()
            .publish(ShynkickMsegBank { layers });
    }
    fn map<F: Fn(&Curves) -> R, R>(&self, f: F) -> R {
        f(&self.reader.snapshot().layers.map(|l| {
            [l.pitch, l.amp, l.cutoff].map(|c| {
                c.nodes()
                    .iter()
                    .map(|n| [n.time_ms, n.value, n.tension])
                    .collect()
            })
        }))
    }
}

#[test]
fn float_display_roundtrips() {
    let p = ShynkickParams::default();
    for l in p.layers() {
        for param in [
            &l.gain,
            &l.smp_tilt,
            &p.out_gain,
            &l.pan,
            &l.harm,
            &l.clap_jit,
            &l.humanize,
            &l.smp_start,
            &l.smp_end,
            &l.flt_res,
            &p.audition_vel,
            &l.harm_tilt,
            &l.phase,
            &l.tune_st,
            &l.fine_ct,
            &l.fm_ratio,
            &l.fm_idx,
            &p.len_ms,
            &l.clap_spr,
            &l.clap_dec,
            &l.smp_fi,
            &l.smp_fo,
            &l.smp_off,
            &l.smp_lp,
            &l.smp_hp,
        ] {
            for n in [0., 0.123, 0.5, 0.876, 1., param.default_normalized_value()] {
                let text = param.normalized_value_to_string(n, true);
                let parsed = param.string_to_normalized_value(&text).unwrap();
                assert!(
                    (n - parsed).abs() < 0.014,
                    "{} {text}: {n} -> {parsed}",
                    param.name()
                );
                assert_eq!(
                    text,
                    param.normalized_value_to_string(parsed, true),
                    "{}",
                    param.name()
                );
            }
        }
    }
}

#[test]
fn no_negative_zero() {
    use Unit::*;
    for unit in [
        Db, Pan, Percent, Tilt, Degrees, Semitones, Cents, Ratio, Index, Ms, Fade, Offset, Hz,
    ] {
        assert!(!unit.format(-0.0001).starts_with("-0"));
    }
}
