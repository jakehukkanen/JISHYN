//! Resolve live modulation ranges without depending on the editor event context.
use crate::params::{FxSlotPluginParams, JishynPluginParams};
use dsp::mod_matrix::{ModDestination, ModSlot};
use jishyn_dsp::{self as dsp, FilterMode, FxType};
use jishyn_ui::fx_units::{
    format_distortion_drive_value, format_filter_drive_value, format_fx_filter_drive_value,
    format_fx_slot_param_value, format_hz, format_insert_drive_value, format_osc_warp_value,
};
use jishyn_ui::widgets::format_mod_range_tooltip_values;
use nih_plug::prelude::{FloatParam, Param};

fn range(slot: ModSlot, base: f32, fmt: impl Fn(f32) -> String) -> String {
    format_mod_range_tooltip_values(slot.destination, base, slot.depth, slot.bipolar, |n, _| {
        fmt(n)
    })
}

fn percent(n: f32) -> String {
    format!("{:.0}%", 100.0 * n)
}

/// The knob is skewed, but the voice applies modulation linearly in milliseconds.
pub(super) fn format_glide_ms(param: &FloatParam, norm: f32, offset: Option<f32>) -> String {
    let ms = match offset {
        Some(delta) => (param.unmodulated_plain_value() + delta * 500.0).clamp(0.0, 500.0),
        None => param.preview_plain(norm),
    };
    format!("{ms:.1} ms")
}

pub(super) fn format_slot_range_tooltip(
    p: &JishynPluginParams,
    filter_db: bool,
    warp_db: bool,
    slot: ModSlot,
) -> String {
    use ModDestination::*;
    let d = slot.destination;
    let r = &p.routing;
    let normal = |param: &FloatParam| {
        range(slot, param.unmodulated_normalized_value(), |n| {
            param.normalized_value_to_string(n, true)
        })
    };
    match d {
        GlobalCoarse => range(slot, 0.0, percent),
        FxSlotParam {
            bus,
            slot: index,
            param,
        } if (3..51).contains(&param)
            && FxType::from(p.fx_bus_slots(bus as usize)[index as usize].fx_type.value())
                == FxType::ParametricEq =>
        {
            let i = param as usize;
            let n = p.fx_eq_bank.load().slot(bus as usize, index as usize).bands[i / 3 - 1]
                .normalized(i % 3);
            range(slot, n, |n| {
                format_fx_slot_param_value(FxType::ParametricEq, false, 0, i, n)
            })
        }
        FxSlotParam {
            bus,
            slot: index,
            param,
        } => fx_range(
            &p.fx_bus_slots(bus as usize)[index as usize],
            param as usize,
            filter_db,
            slot,
        ),
        NoiseColor => normal(&p.noise.color),
        NoiseStereo => normal(&p.noise.stereo),
        NoiseLevel => normal(&p.noise.level),
        NoisePan => normal(&p.noise.pan),
        NoiseFilterSend => normal(&r.noise_flt_bal),
        FilterMix => normal(&r.filter_mix),
        FeedbackAmount => normal(&r.feedback_amount),
        GlideMs => format_mod_range_tooltip_values(
            d,
            p.glide_ms.unmodulated_normalized_value(),
            slot.depth,
            slot.bipolar,
            |norm, offset| format_glide_ms(&p.glide_ms, norm, offset),
        ),
        SubCutoff => normal(&p.sub_bus.cutoff),
        SubDrive => normal(&p.sub_bus.drive),
        SubLevel => normal(&p.sub_bus.level),
        BusALevel => normal(p.fx_bus_level_param(0)),
        BusAPan => normal(p.fx_bus_pan_param(0)),
        BusBLevel => normal(p.fx_bus_level_param(1)),
        BusBPan => normal(p.fx_bus_pan_param(1)),
        BusCLevel => normal(p.fx_bus_level_param(2)),
        BusCPan => normal(p.fx_bus_pan_param(2)),
        Osc1FilterSend => normal(&r.osc1_flt_bal),
        Osc2FilterSend => normal(&r.osc2_flt_bal),
        Osc3FilterSend => normal(&r.osc3_flt_bal),
        Osc4FilterSend => normal(&r.osc4_flt_bal),
        ModSeq1Rate | ModSeq2Rate | ModSeq3Rate | ModSeq4Rate | ModSeq5Rate | ModSeq6Rate
        | ModSeq7Rate | ModSeq8Rate => {
            let i = (0..8)
                .find(|&i| ModDestination::modseq_rate(i) == d)
                .unwrap();
            let seq = &p.modseqs[i];
            let mode = seq.sync_mode.value().into();
            range(slot, seq.rate.unmodulated_normalized_value(), |n| {
                super::modseq::bottom_bars::format_rate(mode, n)
            })
        }
        ModSeq1Row | ModSeq2Row | ModSeq3Row | ModSeq4Row | ModSeq5Row | ModSeq6Row
        | ModSeq7Row | ModSeq8Row => {
            let i = d.index() - ModSeq1Row.index();
            range(slot, p.modseqs[i].start_row.value() as u8 as f32, |n| {
                if n >= 0.5 {
                    "Row 2".into()
                } else {
                    "Row 1".into()
                }
            })
        }
        Insert1Mix | Insert2Mix => normal(&r.inserts[usize::from(d == Insert2Mix)].mix),
        Insert1Drive | Insert2Drive => {
            let ins = &r.inserts[usize::from(d == Insert2Drive)];
            range(slot, ins.drive.unmodulated_normalized_value(), |n| {
                format_insert_drive_value(ins.mode.value().into(), n)
            })
        }
        Filter1Mix | Filter2Mix => {
            let f = &p.filters[usize::from(d == Filter2Mix)];
            normal(&f.mix)
        }
        Filter1Res | Filter2Res => {
            let f = &p.filters[usize::from(d == Filter2Res)];
            normal(&f.resonance)
        }
        Filter1Cutoff | Filter2Cutoff => {
            let f = &p.filters[usize::from(d == Filter2Cutoff)];
            range(slot, dsp::cutoff_hz_to_norm(f.cutoff.value()), |n| {
                if FilterMode::from(f.mode.value()) == FilterMode::TalkWah {
                    percent(n)
                } else {
                    format_hz(dsp::cutoff_norm_to_hz(n))
                }
            })
        }
        Filter1Drive | Filter2Drive => {
            let f = &p.filters[usize::from(d == Filter2Drive)];
            range(slot, f.drive.unmodulated_normalized_value(), |n| {
                format_filter_drive_value(f.mode.value().into(), n, filter_db)
            })
        }
        Filter1Aux | Filter2Aux => {
            let f = &p.filters[usize::from(d == Filter2Aux)];
            range(slot, f.aux.unmodulated_normalized_value(), |n| {
                if FilterMode::from(f.mode.value()).is_multi() {
                    format_hz(dsp::filter::aux_to_freq2_hz(n))
                } else {
                    percent(n)
                }
            })
        }
        Osc1WtPos | Osc2WtPos | Osc3WtPos | Osc4WtPos => {
            normal(&p.oscs[d.index() - Osc1WtPos.index()].wt_pos)
        }
        Osc1Pan | Osc2Pan | Osc3Pan | Osc4Pan => normal(&p.oscs[d.index() - Osc1Pan.index()].pan),
        Osc1Level | Osc2Level | Osc3Level | Osc4Level => {
            normal(&p.oscs[d.index() - Osc1Level.index()].level)
        }
        Osc1Pitch | Osc2Pitch | Osc3Pitch | Osc4Pitch => {
            normal(&p.oscs[d.index() - Osc1Pitch.index()].pitch)
        }
        Osc1Phase | Osc2Phase | Osc3Phase | Osc4Phase => {
            normal(&p.oscs[d.index() - Osc1Phase.index()].phase)
        }
        Osc1Ratio | Osc2Ratio | Osc3Ratio | Osc4Ratio => {
            normal(&p.oscs[d.index() - Osc1Ratio.index()].ratio)
        }
        Osc1Coarse | Osc2Coarse | Osc3Coarse | Osc4Coarse => {
            normal(&p.oscs[d.index() - Osc1Coarse.index()].coarse)
        }
        Osc1Detune | Osc2Detune | Osc3Detune | Osc4Detune => {
            normal(&p.oscs[d.index() - Osc1Detune.index()].detune)
        }
        Osc1Spread | Osc2Spread | Osc3Spread | Osc4Spread => {
            normal(&p.oscs[d.index() - Osc1Spread.index()].spread)
        }
        Osc1UniBlend | Osc2UniBlend | Osc3UniBlend | Osc4UniBlend => {
            normal(&p.oscs[d.index() - Osc1UniBlend.index()].uni_blend)
        }
        Osc1UniWtSpread | Osc2UniWtSpread | Osc3UniWtSpread | Osc4UniWtSpread => {
            normal(&p.oscs[d.index() - Osc1UniWtSpread.index()].uni_wt_spread)
        }
        Osc1UniWarpSpread | Osc2UniWarpSpread | Osc3UniWarpSpread | Osc4UniWarpSpread => {
            normal(&p.oscs[d.index() - Osc1UniWarpSpread.index()].uni_warp_spread)
        }
        Osc1HzOffset | Osc2HzOffset | Osc3HzOffset | Osc4HzOffset => {
            let hz = &p.oscs[d.index() - Osc1HzOffset.index()].hz_offset;
            range(
                slot,
                dsp::oscillator::osc_hz_offset_to_norm(hz.value()),
                |n| {
                    let target = dsp::oscillator::osc_hz_offset_from_norm(n);
                    hz.normalized_value_to_string(hz.preview_normalized(target), true)
                },
            )
        }
        Osc1Warp | Osc2Warp | Osc3Warp | Osc4Warp => {
            let o = &p.oscs[d.index() - Osc1Warp.index()];
            range(slot, o.warp1_amount.unmodulated_normalized_value(), |n| {
                format_osc_warp_value(o.warp1_mode.value().into(), n, warp_db)
            })
        }
        Osc1ModDepth | Osc2ModDepth | Osc3ModDepth | Osc4ModDepth => {
            let o = &p.oscs[d.index() - Osc1ModDepth.index()];
            range(slot, o.warp2_amount.unmodulated_normalized_value(), |n| {
                format_osc_warp_value(o.warp2_mode.value().into(), n, warp_db)
            })
        }
    }
}

pub(super) fn eq_destination_label(bus: &str, index: usize) -> String {
    let control = if index < 3 {
        ["Scale", "Gain", "Mix"][index].to_owned()
    } else {
        format!("B{} {}", index / 3, ["Freq", "Gain", "Q"][index % 3])
    };
    format!("Bus {bus} · EQ · {control}")
}
fn fx_range(f: &FxSlotPluginParams, index: usize, db: bool, slot: ModSlot) -> String {
    let ty = FxType::from(f.fx_type.value());
    if (ty == FxType::MultibandComp && index < 12)
        || (ty == FxType::Comp && index < 11)
        || (ty == FxType::Color && index < 13)
        || (ty == FxType::ParametricEq && index < 3)
    {
        return range(
            slot,
            f.param_at(index).unmodulated_normalized_value(),
            |n| format_fx_slot_param_value(ty, false, 0, index, n),
        );
    }
    let knob = index % 4;
    let group = index / 4;
    let (param, eq, tab) = match (ty, group) {
        (FxType::MultibandDist, 1..=3) => {
            (f.mb_bands[group - 1].param_at(knob), false, group as u8)
        }
        (FxType::Ott, 2) if knob < 2 => (f.param_at(index), false, 1),
        (FxType::Reverb, 2) => (f.param_at(index), false, 1),
        (_, 0 | 1) => (f.param_at(index), group == 1, 0),
        _ => return range(slot, 0.0, percent),
    };
    let mode = FilterMode::from(f.filter_mode.value());
    range(slot, param.unmodulated_normalized_value(), |n| {
        match (ty, index) {
            (FxType::Off, _) => percent(n),
            (FxType::MultibandDist, 4 | 8 | 12) => {
                format_distortion_drive_value(f.mb_bands[group - 1].mode.value().into(), n)
            }
            (FxType::Distortion, 1) => {
                format_distortion_drive_value(f.distortion_mode.value().into(), n)
            }
            (FxType::Filter, 0 | 1) if mode == FilterMode::TalkWah => percent(n),
            (FxType::Filter, 2) => format_fx_filter_drive_value(mode, n, db),
            (FxType::Chorus, 0) if f.chorus_sync.value() => {
                dsp::CHORUS_SYNC_LABELS[dsp::chorus_sync_index(n)].to_string()
            }
            _ => format_fx_slot_param_value(ty, eq, tab, knob, n),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::{FxTypeParam, InsertModeParam};
    use dsp::mod_matrix::{ModDestination::*, NUM_MOD_DESTS, NUM_VOICE_MOD_DESTS};
    use nih_plug::prelude::EnumParam;

    fn tooltip(
        p: &JishynPluginParams,
        destination: ModDestination,
        depth: f32,
        bipolar: bool,
    ) -> String {
        format_slot_range_tooltip(
            p,
            true,
            true,
            ModSlot {
                destination,
                depth,
                bipolar,
                ..Default::default()
            },
        )
    }

    #[test]
    fn all_destinations() {
        let p = JishynPluginParams::default();
        assert_eq!(NUM_VOICE_MOD_DESTS, 112);
        assert_eq!(NUM_MOD_DESTS, 4702);
        for i in 0..NUM_MOD_DESTS {
            let dest = ModDestination::from_index(i).unwrap();
            for (depth, bipolar) in [(0.25, false), (-0.25, false), (0.25, true), (-0.25, true)] {
                let text = tooltip(&p, dest, depth, bipolar);
                let (base, end) = text.split_once(" → ").unwrap();
                assert!(
                    !base.is_empty() && !end.starts_with(' '),
                    "{dest:?}: {text}"
                );
                assert_eq!(end.contains('↔'), bipolar);
            }
        }
    }

    #[test]
    fn pitch_intervals() {
        let p = JishynPluginParams::default();
        let t = |d, n, b| tooltip(&p, d, n, b);
        for (dest, octave) in [(Osc1Pitch, 0.125), (GlobalCoarse, 0.25)] {
            let pct = if dest == GlobalCoarse { "25" } else { "12.5" };
            assert_eq!(
                t(dest, octave, false),
                format!("0.00 st → +12.00 st (+12.00 st / +{pct}%)")
            );
            assert_eq!(
                t(dest, octave, true),
                format!("0.00 st → -12.00 st ↔ +12.00 st (±12.00 st / +{pct}%)")
            );
        }
        assert_eq!(
            t(Osc1Pitch, -0.25, false),
            "0.00 st → -24.00 st (-24.00 st / -25%)"
        );
        assert_eq!(
            t(GlobalCoarse, -0.5, false),
            "0.00 st → -24.00 st (-24.00 st / -50%)"
        );
        assert_eq!(
            t(GlobalCoarse, 1.0, true),
            "0.00 st → -48.00 st ↔ +48.00 st (±48.00 st / +100%)"
        );
        assert_eq!(
            t(Osc1Pitch, 1.0, false),
            "0.00 st → +48.00 st (+48.00 st / +100%)"
        );
        assert_eq!(
            t(Osc1Pitch, -1.0, true),
            "0.00 st → -48.00 st ↔ +48.00 st (±96.00 st / -100%)"
        );
        assert_eq!(
            t(Osc1Coarse, 1.0, true),
            "0.00 st → -128.00 st ↔ +128.00 st (±128.00 st / +100%)"
        );
    }

    #[test]
    fn glide_modulates_in_linear_milliseconds() {
        use nih_plug::prelude::FloatRange;
        let mut p = JishynPluginParams::default();
        assert_eq!(tooltip(&p, GlideMs, 0.5, false), "0.0 ms → 250.0 ms (+50%)");
        p.glide_ms = FloatParam::new(
            "Glide",
            50.0,
            FloatRange::Skewed {
                min: 0.0,
                max: 500.0,
                factor: FloatRange::skew_factor(-1.5),
            },
        );
        assert_eq!(
            tooltip(&p, GlideMs, -0.25, false),
            "50.0 ms → 0.0 ms (-25%)"
        );
        assert_eq!(
            tooltip(&p, GlideMs, 0.25, true),
            "50.0 ms → 0.0 ms ↔ 175.0 ms (+25%)"
        );
    }

    #[test]
    fn wrapped_phase_and_extended_ratio() {
        let p = JishynPluginParams::default();
        assert_eq!(tooltip(&p, Osc1Phase, -0.25, false), "0° → 270° (-25%)");
        assert_eq!(
            tooltip(&p, Osc1Ratio, 1.0, true),
            "1.000 × → 0.000 × ↔ 33.000 × (+100%)"
        );
    }

    #[test]
    fn filter_and_insert_modes() {
        let mut p = JishynPluginParams::default();
        assert_eq!(
            tooltip(&p, Filter1Cutoff, -0.25, false),
            "20.0 kHz → 5.35 kHz (-25%)"
        );
        assert_eq!(
            format_slot_range_tooltip(
                &p,
                false,
                false,
                ModSlot {
                    destination: Filter1Drive,
                    depth: 0.25,
                    ..Default::default()
                }
            ),
            "0% → 25% (+25%)"
        );
        assert_eq!(
            tooltip(&p, Filter1Drive, 0.25, false),
            "+0.0 dB → +4.9 dB (+25%)"
        );
        assert_eq!(
            tooltip(&p, Insert1Drive, 0.25, false),
            "+9.0 dB → +18.0 dB (+25%)"
        );
        p.routing.inserts[0].mode = EnumParam::new("Mode", InsertModeParam::FreqShifter);
        assert_eq!(
            tooltip(&p, Insert1Drive, 0.25, false),
            "-250 Hz → 0.0 Hz (+25%)"
        );
    }

    #[test]
    fn active_fx_tabs() {
        let mut p = JishynPluginParams::default();
        let mut check = |ty, index, expected: &str| {
            p.fx_slots[0].fx_type = EnumParam::new("Type", ty);
            assert_eq!(
                tooltip(
                    &p,
                    ModDestination::fx_bus_slot_param(0, 0, index),
                    0.25,
                    false
                ),
                expected
            );
        };
        check(FxTypeParam::Distortion, 1, "+18.0 dB → +27.0 dB (+25%)");
        for i in 8..11 {
            check(FxTypeParam::Reverb, i, "0% → 25% (+25%)");
        }
        check(FxTypeParam::Reverb, 11, "500 Hz → 1.26 kHz (+25%)");
        check(FxTypeParam::Ott, 8, "-18.0 dB → -9.0 dB (+25%)");
        for i in [10, 11] {
            check(FxTypeParam::Ott, i, "0% → 25% (+25%)");
        }
        for i in [4, 8, 12] {
            check(FxTypeParam::MultibandDist, i, "+10.8 dB → +19.8 dB (+25%)");
            check(FxTypeParam::MultibandDist, i + 1, "+0% → +50% (+25%)");
            check(
                FxTypeParam::MultibandDist,
                i + 2,
                "+0.0 dB → +9.0 dB (+25%)",
            );
            check(FxTypeParam::MultibandDist, i + 3, "100% → 100% (+25%)");
        }
    }

    #[test]
    fn eq_labels_and_live_ranges_cover_all_bands() {
        use jishyn_ui::fx_units::{fx_slot_param_label, parse_fx_slot_param_value};
        let mut p = JishynPluginParams::default();
        p.fx_slots[0].fx_type = EnumParam::new("Type", FxTypeParam::ParametricEq);
        let mut c = dsp::EqSlotConfig::default();
        for b in &mut c.bands {
            b.used = true;
            b.gain_db = 6.;
            b.q = 2.;
            b.freq_hz = 400.;
        }
        let mut bank = dsp::FxEqBank::default();
        bank.set(0, 0, c);
        p.fx_eq_bank.store_value(bank);
        assert_eq!(eq_destination_label("A", 0), "Bus A · EQ · Scale");
        assert_eq!(eq_destination_label("C", 50), "Bus C · EQ · B16 Q");
        for i in 0..51 {
            let ty = FxType::ParametricEq;
            let (label, base) = if i < 3 {
                (
                    ["SCALE", "GAIN", "MIX"][i].to_string(),
                    p.fx_slots[0].param_at(i).unmodulated_normalized_value(),
                )
            } else {
                (
                    format!("B{} {}", i / 3, ["FREQ", "GAIN", "Q"][i % 3]),
                    c.bands[i / 3 - 1].normalized(i % 3),
                )
            };
            assert_eq!(fx_slot_param_label(ty, false, false, 0, i), label);
            let fmt = |n| format_fx_slot_param_value(ty, false, 0, i, n);
            let text = fmt(base);
            let parsed = parse_fx_slot_param_value(ty, false, 0, i, &text).unwrap();
            assert!((parsed - base).abs() < 0.002, "{i} {text}");
            let dest = ModDestination::fx_bus_slot_param(0, 0, i);
            assert_eq!(
                tooltip(&p, dest, 0.25, false),
                format!("{} → {} (+25%)", text, fmt((base + 0.25).min(1.)))
            );
        }
    }
}
