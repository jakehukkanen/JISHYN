use crate::{config::ShynkickConfig, params::*};
use base64::{Engine, prelude::BASE64_STANDARD};
use jishyn_dsp::{FxRackOrder, FxSlotParams, LoadedSample, shynkick::*};
use jishyn_ui::fx_rack::params::FxTypeParam;
use nih_plug::{params::persist::PersistentField, prelude::*};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

pub const NAMES: [&str; 10] = [
    "Init Kick",
    "Punch Tech F1",
    "Dispersed Hard Kick",
    "Deep 808 Sub",
    "Tight Synth Snare",
    "Metallic FM Shell",
    "Crisp Acoustic Snare",
    "Classic 4-Tap Clap",
    "Wide Room Clap",
    "Zap Perc",
];

#[derive(Clone, Serialize, Deserialize)]
pub struct ShynkickPreset {
    version: u32,
    pub name: String,
    params: BTreeMap<String, f32>,
    mseg_bank: Curves,
    fx_order: FxRackOrder,
    #[serde(default)]
    fx_eq_bank: jishyn_dsp::FxEqBank,
    #[serde(default)]
    fx_curve_bank: jishyn_dsp::FxCurveBank,
    fx_ir: BTreeMap<String, String>,
    sample_paths: [PathBuf; 6],
    #[serde(default, skip_serializing_if = "empty")]
    embedded_wav: [Option<Arc<String>>; 6],
}
fn empty(w: &[Option<Arc<String>>; 6]) -> bool {
    w.iter().all(Option::is_none)
}
pub fn decode(path: &Path, data: &str) -> Option<LoadedSample> {
    decode_wav_bytes(path, &BASE64_STANDARD.decode(data).ok()?).ok()
}

impl ShynkickPreset {
    pub fn capture(p: &ShynkickParams) -> Self {
        Self {
            version: 1,
            name: p.preset_name.lock().unwrap().clone(),
            // SAFETY: all pointers come from the borrowed live parameter bank.
            params: p
                .param_map()
                .into_iter()
                .map(|(id, ptr, _)| (id, unsafe { ptr.unmodulated_plain_value() }))
                .collect(),
            mseg_bank: p.mseg_bank.map(Clone::clone),
            fx_order: p.order.snapshot(),
            fx_curve_bank: p.fx_curve_bank.snapshot(),
            fx_eq_bank: p.fx_eq_bank.snapshot(),
            fx_ir: p.ir.lock().unwrap().clone(),
            sample_paths: p.sample_paths.lock().unwrap().clone(),
            embedded_wav: p.embedded.lock().unwrap().clone(),
        }
    }
    pub fn save(&self, path: &Path, config: &ShynkickConfig) -> io::Result<()> {
        let mut disk = self.clone();
        let root = config.root();
        for (i, rel) in disk.sample_paths.iter_mut().enumerate() {
            if rel.is_absolute() {
                *rel = rel
                    .strip_prefix(root.as_deref().ok_or(io::ErrorKind::InvalidInput)?)
                    .map_err(io::Error::other)?
                    .into();
            }
            if !config.preset_embed_samples {
                disk.embedded_wav[i] = None;
            } else if !rel.as_os_str().is_empty() && disk.embedded_wav[i].is_none() {
                let file = root
                    .as_ref()
                    .and_then(|r| resolve_sample_path(r, rel))
                    .ok_or(io::ErrorKind::NotFound)?;
                disk.embedded_wav[i] = Some(Arc::new(BASE64_STANDARD.encode(fs::read(file)?)));
            }
        }
        fs::write(path, serde_json::to_vec_pretty(&disk)?)
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        let mut s: Self = serde_json::from_slice(&fs::read(path)?)?;
        if s.version != 1
            || s.sample_paths
                .iter()
                .flat_map(|p| p.components())
                .any(|c| !matches!(c, Component::Normal(_)))
            || s.mseg_bank
                .iter()
                .flatten()
                .any(|c| c.is_empty() || c.len() > MAX_SHYNKICK_MSEG_NODES)
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // Sparse version 1 patches predate the change to the keytrack default.
        s.params.entry("keytrack".into()).or_insert(1.);
        Ok(s)
    }
    pub fn apply(&self, p: &ShynkickParams, gui: &dyn GuiContext) {
        for (id, ptr, _) in p.param_map() {
            let v = match self.params.get(&id) {
                Some(&value) => value,
                None if id.starts_with("mbc_n_") || id.contains("_mbc_n_") => 0.,
                None => continue,
            };
            // SAFETY: these are the host's live parameters, held by p for the entire gesture.
            unsafe {
                if ptr.unmodulated_plain_value() != v {
                    gui.raw_begin_set_parameter(ptr);
                    gui.raw_set_parameter_normalized(ptr, ptr.preview_normalized(v).clamp(0., 1.));
                    gui.raw_end_set_parameter(ptr);
                }
            }
        }
        self.restore_fields(p);
    }
    fn restore_fields(&self, p: &ShynkickParams) {
        *p.preset_name.lock().unwrap() = self.name.clone();
        p.order.store(self.fx_order);
        p.fx_curve_bank.store(self.fx_curve_bank.clone());
        p.fx_eq_bank.store(self.fx_eq_bank);
        *p.ir.lock().unwrap() = self.fx_ir.clone();
        p.mseg_bank.set(self.mseg_bank.clone());
        *p.embedded.lock().unwrap() = self.embedded_wav.clone();
        *p.sample_paths.lock().unwrap() = self.sample_paths.clone();
    }
    // Resolve parameter IDs once per selection rather than rebuilding the map each frame.
    pub fn label(&self, p: Arc<ShynkickParams>) -> impl Fn() -> String + use<> {
        let watch: Vec<_> = p
            .param_map()
            .into_iter()
            .filter_map(|(id, ptr, _)| Some((ptr, *self.params.get(&id)?)))
            .collect();
        let baseline = self.clone();
        move || {
            // SAFETY: the closure owns p, which owns every watched parameter.
            let changed = watch.iter().any(|(ptr, v)| unsafe {
                (ptr.unmodulated_plain_value() - v).abs() > 1e-5 * v.abs().max(1.)
            }) || p.order.snapshot() != baseline.fx_order
                || **p.fx_curve_bank.current.load() != baseline.fx_curve_bank
                || p.fx_eq_bank.snapshot() != baseline.fx_eq_bank
                || *p.sample_paths.lock().unwrap() != baseline.sample_paths
                || *p.ir.lock().unwrap() != baseline.fx_ir
                || p.mseg_bank
                    .reader
                    .snapshot()
                    .layers
                    .iter()
                    .zip(&baseline.mseg_bank)
                    .any(|(l, curves)| {
                        [&l.pitch, &l.amp, &l.cutoff].into_iter().zip(curves).any(
                            |(curve, saved)| {
                                curve
                                    .nodes()
                                    .iter()
                                    .map(|n| [n.time_ms, n.value, n.tension])
                                    .ne(saved.iter().copied())
                            },
                        )
                    });
            format!("{}{}", baseline.name, if changed { " *" } else { "" })
        }
    }
}

fn value(p: &mut FloatParam, v: f32) {
    *p = FloatParam::new(p.name(), v, p.range());
}
fn curve(points: [(f32, f32); 3]) -> DrumMsegCurve {
    DrumMsegCurve::new(
        &points.map(|(time_ms, value)| DrumMsegNode {
            time_ms,
            value,
            tension: 0.,
        }),
        4000.,
    )
}
pub fn factory(i: usize) -> ShynkickParams {
    let mut p = ShynkickParams::default();
    *p.preset_name.lock().unwrap() = NAMES[i].into();
    if i == 0 {
        return p;
    }
    // Duration, attack frequency, pitch settling time, body frequency and tail level.
    let (len, attack, fall, body, tail) = match i {
        1 => (315., 285., 28., 43.65, 0.42),
        2 => (490., 400., 52., 49., 0.6),
        3 => (1750., 94., 65., 36.71, 0.8),
        4 => (155., 350., 16., 195., 0.24),
        5 => (280., 530., 32., 245., 0.35),
        6 => (345., 315., 19., 174., 0.18),
        7 => (285., 200., 15., 150., 0.4),
        8 => (570., 200., 15., 150., 0.58),
        _ => (190., 1650., 145., 86., 0.22),
    };
    value(&mut p.len_ms, len);
    value(&mut p.out_gain, -8.);
    p.l1.kind = EnumParam::new("Layer", LayerKindParam::Off);
    p.mseg_bank.edit(|b| {
        let l = &mut b.layers[0];
        l.pitch = curve([(0., attack), (fall, body), (len, body * 0.97)]);
        l.amp = curve([(0., 1.), (len * 0.32, tail), (len, 0.)]);
        b.layers[1].amp = curve([(0., 0.85), (len * 0.45, 0.35), (len, 0.)]);
    });
    match i {
        1 | 2 => {
            p.l0.osc_mode = EnumParam::new("Oscillator", OscModeParam::Harmonic);
            value(&mut p.l0.harm, if i == 1 { 0.22 } else { 0.65 });
        }
        3 => {
            p.keytrack = BoolParam::new("Keytrack", true);
            value(&mut p.l0.phase, 35.);
        }
        4..=6 => {
            p.l1.kind = EnumParam::new("Layer", LayerKindParam::NoiseClap);
            value(&mut p.l1.gain, if i == 6 { -1. } else { -5. });
            if i == 5 {
                p.l0.osc_mode = EnumParam::new("Oscillator", OscModeParam::FmPair);
                value(&mut p.l0.fm_idx, 3.8);
                value(&mut p.l0.fm_ratio, 2.73);
            }
            if i == 6 {
                p.l1.noise_col = EnumParam::new("Color", NoiseColorParam::Pink);
            }
        }
        7 | 8 => {
            p.l0.kind = EnumParam::new("Layer", LayerKindParam::NoiseClap);
            p.l0.nc_mode = EnumParam::new("Mode", NoiseClapModeParam::Clap);
            value(&mut p.l0.clap_spr, if i == 7 { 11. } else { 19. });
            value(&mut p.l0.clap_dec, len * 0.46);
        }
        _ => {
            p.l0.osc_mode = EnumParam::new("Oscillator", OscModeParam::Triangle);
        }
    }
    let fx = match i {
        1 => FxTypeParam::JSatClipper,
        2 => FxTypeParam::Diopser,
        8 => FxTypeParam::Reverb,
        _ => return p,
    };
    let slot = &mut p.routing.bus_a.slots[0];
    slot.enabled = BoolParam::new("Enabled", true);
    slot.fx_type = EnumParam::new("Type", fx);
    let mut defaults = FxSlotParams::default_params_for_type(fx.into());
    // Retain the clap transient before the room's first reflection.
    if i == 8 {
        defaults[3] = 0.28;
    }
    let defaults = defaults
        .into_iter()
        .chain(FxSlotParams::default_eq_params_for_type(fx.into()))
        .chain(FxSlotParams::default_extra_params_for_type(fx.into()));
    for (param, v) in [
        &mut slot.p1,
        &mut slot.p2,
        &mut slot.p3,
        &mut slot.p4,
        &mut slot.p5,
        &mut slot.p6,
        &mut slot.p7,
        &mut slot.p8,
        &mut slot.p9,
        &mut slot.p10,
        &mut slot.p11,
        &mut slot.p12,
    ]
    .into_iter()
    .zip(defaults)
    {
        value(param, v);
    }
    let mut order = p.order.snapshot();
    order.reconcile_with_active_mask([1, 0, 0]);
    p.order.store(order);
    p
}

#[test]
fn portable_preset_roundtrip() {
    let root = std::env::temp_dir().join(format!("shynkick-bank-{}", std::process::id()));
    fs::create_dir_all(root.join("new")).unwrap();
    let wav = root.join("new/hit.wav");
    encode_wav_24bit(&wav, &[0.5; 64], &[0.5; 64], 48000, None, None).unwrap();
    let file = root.join("sound.json");
    let mut config = ShynkickConfig {
        sample_root_dir: Some(root.clone()),
        ..Default::default()
    };
    let p = factory(2);
    let mut curves = jishyn_dsp::FxCurveBank::default();
    curves.set(
        0,
        0,
        jishyn_dsp::TransferCurvePreset::Glue4to1.to_curve(jishyn_dsp::CurveFloorDb::Db72),
    );
    let mut bands = [jishyn_dsp::MbBandSettings::default(); 5];
    for (i, b) in bands.iter_mut().enumerate() {
        b.curve = jishyn_dsp::TransferCurvePreset::ALL[i].to_curve(jishyn_dsp::CurveFloorDb::Db72);
        b.values[1] = i as f32 / 5.;
        b.solo = i == 2;
    }
    curves.set_bands(0, 1, bands);
    p.fx_curve_bank.store(curves.clone());
    p.sample_paths.lock().unwrap()[1] = "old/hit.wav".into();
    let preset = ShynkickPreset::capture(&p);
    preset.save(&file, &config).unwrap();
    let loaded = ShynkickPreset::load(&file).unwrap();
    assert_eq!(loaded.params, preset.params);
    assert_eq!(loaded.fx_order, preset.fx_order);
    assert!(empty(&loaded.embedded_wav));
    let restored = Arc::new(ShynkickParams::default());
    loaded.restore_fields(&restored);
    assert_eq!(restored.fx_curve_bank.snapshot(), curves);
    let mut old = serde_json::to_value(&loaded).unwrap();
    old.as_object_mut().unwrap().remove("fx_curve_bank");
    fs::write(&file, serde_json::to_vec(&old).unwrap()).unwrap();
    ShynkickPreset::load(&file)
        .unwrap()
        .restore_fields(&restored);
    assert_eq!(restored.fx_curve_bank.snapshot(), Default::default());
    loaded.restore_fields(&restored);
    assert_eq!(restored.serialize_fields(), p.serialize_fields());
    assert_eq!(
        resolve_sample_path(&root, &loaded.sample_paths[1]),
        Some(wav.clone())
    );
    let mut legacy = loaded.clone();
    legacy.params.remove("keytrack");
    legacy.save(&file, &config).unwrap();
    assert_eq!(ShynkickPreset::load(&file).unwrap().params["keytrack"], 1.);
    config.preset_embed_samples = true;
    loaded.save(&file, &config).unwrap();
    fs::remove_file(wav).unwrap();
    let embedded = ShynkickPreset::load(&file).unwrap();
    assert_eq!(
        decode(
            &embedded.sample_paths[1],
            embedded.embedded_wav[1].as_ref().unwrap()
        )
        .unwrap()
        .samples_l
        .len(),
        64
    );
    let label = ShynkickPreset::capture(&restored).label(restored.clone());
    assert!(!label().ends_with('*'));
    restored
        .mseg_bank
        .edit(|b| b.layers[0] = Default::default());
    assert!(label().ends_with('*'));
    fs::remove_dir_all(root).unwrap();
}
