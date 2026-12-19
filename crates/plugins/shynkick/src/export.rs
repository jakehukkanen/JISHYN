//! Rebuild a private voice and rack from the same parameter snapshot as playback.
use super::*;
use crate::config::ShynkickConfig;
use jishyn_dsp::{LoadedSample, encode_wav_24bit};
use std::path::{Path, PathBuf};

pub fn render_offline_wav(
    dir: &Path,
    preset: &str,
    params: Arc<ShynkickParams>,
    samples: &[Option<Arc<LoadedSample>>; 6],
    config: &ShynkickConfig,
    tempo: f32,
) -> Result<PathBuf, String> {
    let root = params.root_midi.value() as u8;
    let note = formatters::v2s_i32_note_formatter()(root.into());
    let name: String = preset
        .chars()
        .map(|c| if c == ' ' { '_' } else { c })
        .filter(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    let path = dir.join(format!("SHYNKICK_{name}_{note}.wav"));
    let rate = f32::from_bits(params.rate.load(Ordering::Relaxed));
    let mut voice = ShynkickPlugin::new(params, config.clone());
    voice.rate = rate;
    let (delay, active) = voice.refresh();
    voice.factor = config.default_os_render;
    voice.engine.set_sample_rate(rate * voice.factor as f32);
    voice.rack.set_sample_rate(rate);
    voice.rack.prepare_for_params(&voice.fx);
    // The new rack owns its impulse queue, including convolution on parallel lanes.
    let paths = voice.params.ir.lock().unwrap().clone();
    for (bus, lane) in voice.fx.buses.iter().enumerate() {
        for (slot, fx) in lane.slots.iter().enumerate() {
            if fx.fx_type != FxType::Convolution {
                continue;
            }
            let key = jishyn_ui::fx_rack::params::conv_slot_key(bus, slot);
            if let Some(path) = paths.get(&key) {
                let raw = jishyn_dsp::RawImpulse::load_wav(Path::new(path))?;
                let ir = jishyn_dsp::PreparedImpulse::prepare(
                    &raw,
                    rate,
                    fx.params[0],
                    fx.params[1],
                    fx.conv_reverse,
                    fx.conv_normalize,
                );
                voice
                    .rack
                    .convolution_bank()
                    .set_slot_impulse(bus * jishyn_dsp::NUM_FX_SLOTS + slot, Some(Arc::new(ir)));
            }
        }
    }
    voice.gain = util::db_to_gain(voice.params.out_gain.value());
    for (i, sample) in samples.iter().enumerate() {
        if sample.is_some() {
            voice
                .engine
                .sample_queue()
                .enqueue(i, sample.clone())
                .map_err(|_| "Sample queue full")?;
        }
    }
    voice.trigger(root, voice.params.audition_vel.value());
    // Bound feedback tails even for indefinitely sustaining effects.
    let fx_tail_ms = if active { 4000. } else { 0. };
    let frames = ((voice.engine.params.global_len_ms + fx_tail_ms) * rate / 1000.).ceil() as usize
        + voice.latency(delay) as usize;
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for _ in 0..frames {
        let [l, r] = voice.render(tempo, delay as usize);
        left.push(l);
        right.push(r);
    }
    // Preserve intentional attack offsets. The encoder's trim option trims both ends.
    let end = if config.export_trim_silence {
        left.iter()
            .zip(&right)
            .rposition(|(l, r)| l.abs().max(r.abs()) > 0.001)
            .map_or(0, |i| i + 1)
    } else {
        frames
    };
    encode_wav_24bit(
        &path,
        &left[..end],
        &right[..end],
        rate as u32,
        None,
        config.export_normalize_db,
    )?;
    Ok(path)
}

#[test]
fn render_default_hit() {
    let dir = std::env::temp_dir().join(format!("shynkick-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = render_offline_wav(
        &dir,
        "Tech! Punch 04",
        Arc::default(),
        &Default::default(),
        &Default::default(),
        120.,
    )
    .unwrap();
    assert_eq!(file.file_name().unwrap(), "SHYNKICK_Tech_Punch_04_C2.wav");
    let mut reader = hound::WavReader::open(&file).unwrap();
    assert_eq!(reader.spec().bits_per_sample, 24);
    assert_eq!(reader.spec().sample_format, hound::SampleFormat::Int);
    let peak = reader
        .samples::<i32>()
        .map(|v| v.unwrap().abs())
        .max()
        .unwrap() as f32
        / 8388608.;
    assert!(peak > 0.96 && peak <= util::db_to_gain(-0.25));
    drop(reader);
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
