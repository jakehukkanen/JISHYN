//! Shared FX slot parameter display formatters and inverse text parsers (`value_to_string` /
//! `string_to_value`) used identically by `JISHYN` scopes/tooltips and all 14 standalone FX plugins.

use std::sync::Arc;

use jishyn_dsp::filter::cutoff_norm_to_hz;
use jishyn_dsp::fx::tube_resonator::{TUBE_RES_MIDI_SPAN, TUBE_RES_MIN_MIDI};
use jishyn_dsp::{
    CHORUS_SYNC_LABELS, DELAY_SYNC_LABELS, DISTORTION_DRIVE_MAX_DB, DistortionMode, FilterMode,
    FxRackState, FxType, InsertMode, WarpMode, chorus_delay_ms, chorus_delay_ms_to_norm,
    chorus_rate_hz, conv_decay_pct, conv_decay_pct_to_norm, conv_ir_gain_db,
    conv_ir_gain_db_to_norm, conv_predelay_ms, conv_predelay_ms_to_norm, conv_size_ratio,
    conv_size_ratio_to_norm, conv_width_pct, diopser_freq_hz, distortion_drive_db,
    flanger_delay_ms, flanger_feedback, flanger_phase_deg, flanger_rate_hz, format_freq_shift_hz,
    format_tube_res_tune, format_utility_pan, freq_shift_coarse_hz, freq_shift_coarse_norm,
    freq_shift_fine_hz, freq_shift_fine_norm, fx_high_cut_hz, fx_low_cut_hz, limiter_ceil_db,
    limiter_gain_db, limiter_lookahead_ms, limiter_release_ms, mb_band_level_db, mb_out_gain_db,
    mb_xover_high_hz, mb_xover_high_norm, mb_xover_low_hz, mb_xover_low_norm, ott_comp_depth_pct,
    ott_gain_db, ott_time_scale, ott_time_scale_to_norm, parse_freq_shift_hz, phaser_feedback,
    phaser_freq_hz, phaser_phase_deg, phaser_rate_hz, reverb_decay_secs, reverb_decay_secs_to_norm,
    tube_res_decay_ms, tube_res_flt_freq_hz, tube_res_flt_width_oct, tube_res_lfo_rate_hz,
    utility_gain_db_from_norm, utility_width_from_norm,
};
use nih_plug::prelude::{FloatParam, FloatRange, Params};

#[inline]
pub fn format_hz(hz: f32) -> String {
    if hz >= 10_000.0 {
        format!("{:.1} kHz", hz / 1000.0)
    } else if hz >= 1000.0 {
        format!("{:.2} kHz", hz / 1000.0)
    } else {
        format!("{:.0} Hz", hz)
    }
}

/// Formats Reverb RT60 decay time in `ms` (`< 1.0 s`) or `s` (`>= 1.0 s`).
#[inline]
pub fn format_reverb_decay_secs(secs: f32) -> String {
    if secs < 1.0 {
        format!("{:.0} ms", secs * 1000.0)
    } else if secs < 10.0 {
        format!("{:.2} s", secs)
    } else {
        format!("{:.1} s", secs)
    }
}

/// Inverse of [`format_reverb_decay_secs`], accepting `ms` and `s` units (or bare seconds) back to `0.0..=1.0`.
#[inline]
pub fn parse_reverb_decay_secs(text: &str) -> Option<f32> {
    let t = text.trim();
    let secs = if let Some(ms) = strip_suffix_ci(t, "ms") {
        parse_finite(ms)? / 1000.0
    } else if let Some(s) = strip_suffix_ci(t, "s") {
        parse_finite(s)?
    } else {
        parse_finite(t)?
    };
    Some(reverb_decay_secs_to_norm(secs))
}

/// Formats a non-negative pre-gain in dB (matching `JSatClipper` / `Limiter`: `"+0.0 dB"`, `"+36.0 dB"`).
#[inline]
pub fn format_drive_db(db: f32) -> String {
    let clean = if db.abs() < 0.05 { 0.0 } else { db };
    format!("+{clean:.1} dB")
}

/// Mode-aware drive readout for `Distortion` and `MB Dist` FX Units (`dB` for gain modes, `%` for `Crush`).
#[inline]
pub fn format_distortion_drive_value(mode: DistortionMode, norm: f32) -> String {
    let n = norm.clamp(0.0, 1.0);
    mode.drive_gain_db(n)
        .map(format_drive_db)
        .unwrap_or_else(|| format!("{:.0}%", n * 100.0))
}

/// Mode-aware drive readout for `Insert Shapers` (`dB` for gain modes, signed `Hz` for `FreqShifter`, `%` for `Off` / `Bitcrush`).
#[inline]
pub fn format_insert_drive_value(mode: InsertMode, norm: f32) -> String {
    let n = norm.clamp(0.0, 1.0);
    if mode == InsertMode::FreqShifter {
        return format_freq_shift_hz(freq_shift_coarse_hz(n));
    }
    mode.drive_gain_db(n)
        .map(format_drive_db)
        .unwrap_or_else(|| format!("{:.0}%", n * 100.0))
}

/// Mode-aware drive readout for `Filter 1`/`2` (`dB` when `use_db`, else `%`).
#[inline]
pub fn format_filter_drive_value(mode: FilterMode, norm: f32, use_db: bool) -> String {
    let n = norm.clamp(0.0, 1.0);
    if use_db && mode != FilterMode::TalkWah {
        format_drive_db(mode.drive_gain_db(n))
    } else {
        format!("{:.0}%", n * 100.0)
    }
}

/// The Filter FX Unit maps its drive knob to an auxiliary sweep in Scream and Talk-Wah.
#[inline]
pub fn format_fx_filter_drive_value(mode: FilterMode, norm: f32, use_db: bool) -> String {
    let n = norm.clamp(0.0, 1.0);
    if mode == FilterMode::Scream || mode == FilterMode::TalkWah {
        format!("{:.0}%", n * 100.0)
    } else {
        format_filter_drive_value(mode, n, use_db)
    }
}

/// Mode-aware readout for `OSC 1–4` `WARP1`/`WARP2` (`dB` for gain-based shape warps when `use_db`, else `%`).
#[inline]
pub fn format_osc_warp_value(mode: WarpMode, norm: f32, use_db: bool) -> String {
    let n = norm.clamp(0.0, 1.0);
    if use_db {
        if let Some(db) = mode.drive_gain_db(n) {
            return format_drive_db(db);
        }
    }
    format!("{:.0}%", n * 100.0)
}

#[inline]
pub fn format_fx_slot_param_value(
    fx_ty: FxType,
    is_eq: bool,
    mb_tab: u8,
    param_idx: usize,
    norm: f32,
) -> String {
    if fx_ty == FxType::MultibandComp {
        return match param_idx {
            0 => format!("{:.2} Hz", jishyn_dsp::mb_comp_xover1_hz(norm)),
            1 => format!("{:.2} Hz", jishyn_dsp::mb_comp_xover2_hz(norm)),
            2 => format!("{:.2} Hz", jishyn_dsp::mb_comp_xover3_hz(norm)),
            3 | 11 => format!("{:.1}%", norm.clamp(0., 1.) * 100.),
            _ => format!("{:+.2} dB", jishyn_dsp::curve_gain_db(norm)),
        };
    }
    if fx_ty == FxType::Comp {
        let n = norm.clamp(0., 1.);
        return match param_idx {
            0 | 4 | 7 => format!("{:+.2} dB", jishyn_dsp::curve_gain_db(n)),
            1 => format!("{:.3} ms", jishyn_dsp::curve_attack_ms(n)),
            2 => format!("{:.2} ms", jishyn_dsp::curve_release_ms(n)),
            6 => format!("{:.1}%", jishyn_dsp::curve_width_pct(n)),
            8 => format!("{:.2} ms", jishyn_dsp::curve_lookahead_ms(n)),
            9 => format!("{:.1} Hz", jishyn_dsp::curve_sc_freq_hz(n)),
            _ => format!("{:.1}%", 100. * n),
        };
    }
    if fx_ty == FxType::ParametricEq {
        let n = norm.clamp(0., 1.);
        return match param_idx {
            0 => format!("{:+.1}%", 400. * n - 200.),
            1 => format!("{:+.1} dB", 48. * n - 24.),
            2 => format!("{:.1}%", 100. * n),
            i if i % 3 == 0 => format_hz(jishyn_dsp::eq_freq(n)),
            i if i % 3 == 1 => format!("{:+.1} dB", 60. * n - 30.),
            _ => format!("{:.3}", jishyn_dsp::eq_q(n)),
        };
    }
    if fx_ty == FxType::Color {
        let n = norm.clamp(0., 1.);
        return match param_idx {
            2 if n * 72. <= 0.5 => "OFF".into(),
            2 => format!("{:.1} dB", 72. * n - 72.),
            7 => format!("{:+.1}%", 200. * n - 100.),
            8 | 9 => format!(
                "{:+.1} st",
                (n - 0.5) * if param_idx == 8 { 48. } else { 24. }
            ),
            10 | 11 => {
                let hz = jishyn_dsp::color_rack_split_hz(param_idx == 11, n);
                if hz == 0. {
                    "OFF".into()
                } else if hz >= 1000. {
                    format!("{:.3} kHz", hz / 1000.)
                } else {
                    format!("{hz:.1} Hz")
                }
            }
            12 => format!("{:+.1} dB", (n - 0.5) * 48.),
            _ => format!("{:.1}%", 100. * n),
        };
    }
    let n = norm.clamp(0.0, 1.0);
    if fx_ty == FxType::MultibandDist {
        return if mb_tab == 0 || mb_tab == 4 {
            match param_idx {
                0 => format_hz(mb_xover_low_hz(n)),
                1 => format_hz(mb_xover_high_hz(n)),
                2 => format!("{:+.1} dB", mb_out_gain_db(n)),
                _ => format!("{:.0}%", n * 100.0),
            }
        } else {
            match param_idx {
                0 => format_drive_db(distortion_drive_db(n)),
                3 => format!("{:.0}%", n * 100.0),
                1 => format!("{:+.0}%", (n - 0.5) * 200.0),
                _ => format!("{:+.1} dB", mb_band_level_db(n)),
            }
        };
    }
    if is_eq {
        if fx_ty == FxType::TubeResonator {
            return match param_idx {
                0 => format!("{:.0}%", n * 100.0),
                1 => format!("{:.2} Hz", tube_res_lfo_rate_hz(n)),
                2 => format!("{:.1} ms", tube_res_decay_ms(n)),
                _ => format!("{:.0}%", n * 100.0),
            };
        }
        if fx_ty == FxType::Ott {
            return match param_idx {
                0 | 1 => format!("{:.0}%", ott_comp_depth_pct(n)),
                2 | 3 => format!("{:+.1} dB", ott_gain_db(n)),
                _ => String::new(),
            };
        }
        if fx_ty == FxType::Limiter {
            return match param_idx {
                0 => format!("{:.0} ms", limiter_release_ms(n)),
                _ => format!("{:.0}%", n * 100.0),
            };
        }
        if fx_ty == FxType::Flanger {
            return match param_idx {
                0 => format!("{:+.0}%", flanger_feedback(n) * 100.0),
                1 => format!("{:.0}°", flanger_phase_deg(n)),
                2 => format_hz(fx_low_cut_hz(n)),
                _ => format_hz(fx_high_cut_hz(n)),
            };
        }
        if fx_ty == FxType::Phaser {
            return match param_idx {
                0 => format!("{:+.0}%", phaser_feedback(n) * 100.0),
                1 => format!("{:.0}°", phaser_phase_deg(n)),
                2 => format_hz(fx_low_cut_hz(n)),
                _ => format_hz(fx_high_cut_hz(n)),
            };
        }
        if fx_ty == FxType::Chorus {
            return match param_idx {
                0 => format!("{:.2} ms", chorus_delay_ms(n)),
                1 => format!("{:.0}%", n * 95.0),
                2 => format_hz(fx_low_cut_hz(n)),
                _ => format_hz(fx_high_cut_hz(n)),
            };
        }
        if fx_ty == FxType::Filter {
            return format_hz(cutoff_norm_to_hz(n));
        }
        if fx_ty == FxType::FreqShifter {
            return format_hz(mb_xover_high_hz(n));
        }
        if fx_ty == FxType::TalkWah {
            return if param_idx == 0 {
                format!("{:.2}x", jishyn_dsp::talk_wah_peak_scale(n))
            } else {
                format!("{:+.1} dB", jishyn_dsp::talk_wah_drive_db(n))
            };
        }
        if fx_ty == FxType::Convolution {
            return match param_idx {
                0 => format_hz(fx_low_cut_hz(n)),
                1 => {
                    if n >= 0.995 {
                        "Off".to_string()
                    } else {
                        format_hz(fx_high_cut_hz(n))
                    }
                }
                2 => format!("{:.0}%", conv_width_pct(n)),
                _ => {
                    let db = conv_ir_gain_db(n);
                    let clean = if db.abs() < 0.05 { 0.0 } else { db };
                    if clean == 0.0 {
                        "0.0 dB".to_string()
                    } else {
                        format!("{clean:+.1} dB")
                    }
                }
            };
        }
        return match param_idx {
            0 => format_hz(fx_low_cut_hz(n)),
            1 => format_hz(fx_high_cut_hz(n)),
            2 => match fx_ty {
                FxType::Reverb => format!("{:.0} ms", n * 250.0),
                _ => format!("{:.0}%", n * 100.0),
            },
            _ => format!("{:.0}%", n * 200.0),
        };
    }

    match fx_ty {
        FxType::Off => "--".to_string(),
        FxType::Ott => {
            if mb_tab == 1 {
                match param_idx {
                    0 => format!("{:+.1} dB", ott_gain_db(n)),
                    1 => format!("{:.1} ms", jishyn_dsp::ott_lookahead_ms(n)),
                    _ => String::new(),
                }
            } else {
                match param_idx {
                    0 => format!("{:.0}%", n * 100.0),
                    1 => format!("{:.2}x", ott_time_scale(n)),
                    2 | 3 => format!("{:+.1} dB", ott_gain_db(n)),
                    _ => String::new(),
                }
            }
        }
        FxType::Distortion => match param_idx {
            0 | 2 => format!("{:+.0}%", (n - 0.5) * 200.0),
            1 => format_drive_db(distortion_drive_db(n)),
            3 => format!("{:.0}%", n * 100.0),
            _ => String::new(),
        },
        FxType::Chorus => match param_idx {
            0 => format!("{:.2} Hz", chorus_rate_hz(n)),
            2 => format!("{:.2} ms", chorus_delay_ms(n)),
            _ => format!("{:.0}%", n * 100.0),
        },
        FxType::Delay => match param_idx {
            0 => FxRackState::format_delay_sync(n).to_string(),
            _ => format!("{:.0}%", n * 100.0),
        },
        FxType::Reverb => {
            if mb_tab == 1 {
                match param_idx {
                    0..=2 => format!("{:.0}%", n * 100.0),
                    _ => format_hz(fx_high_cut_hz(n)),
                }
            } else {
                match param_idx {
                    0 => format_reverb_decay_secs(reverb_decay_secs(n)),
                    _ => format!("{:.0}%", n * 100.0),
                }
            }
        }
        FxType::JSatClipper => match param_idx {
            0 => format!("+{:.1} dB", n * 24.0),
            1 => format!("{:.1} dB", -18.0 + n * 18.0),
            _ => format!("{:.0}%", n * 100.0),
        },
        FxType::Filter => match param_idx {
            0 => format_hz(cutoff_norm_to_hz(n)),
            2 => format_filter_drive_value(FilterMode::Lp, n, true),
            _ => format!("{:.0}%", n * 100.0),
        },
        FxType::Phaser => match param_idx {
            0 => format!("{:.2} Hz", phaser_rate_hz(n)),
            2 => format_hz(phaser_freq_hz(n)),
            _ => format!("{:.0}%", n * 100.0),
        },
        FxType::Diopser => match param_idx {
            0 => format_hz(diopser_freq_hz(n)),
            _ => format!("{:.0}%", n * 100.0),
        },
        FxType::TubeResonator => match param_idx {
            0 => format_tube_res_tune(n),
            1 => format_hz(tube_res_flt_freq_hz(n)),
            2 => format!("{:.2} oct", tube_res_flt_width_oct(n)),
            _ => format!("{:.0}%", n * 100.0),
        },
        FxType::Utility => match param_idx {
            0 => format!("{:.0}%", utility_width_from_norm(n) * 100.0),
            1 => format_utility_pan(n),
            2 => {
                let db = utility_gain_db_from_norm(n);
                let clean = if db.abs() < 0.05 { 0.0 } else { db };
                if clean == 0.0 {
                    "0.0 dB".to_string()
                } else {
                    format!("{clean:+.1} dB")
                }
            }
            _ => format!("{:.0}%", n * 100.0),
        },
        FxType::Limiter => match param_idx {
            0 => format!("+{:.1} dB", limiter_gain_db(n)),
            1 => format!("{:.1} dB", limiter_ceil_db(n)),
            2 => {
                let ms = limiter_lookahead_ms(n);
                if ms < 0.05 {
                    "0.0 (Clip)".to_string()
                } else {
                    format!("{ms:.1} ms")
                }
            }
            _ => format!("{:.0}%", n * 100.0),
        },
        FxType::Flanger => match param_idx {
            0 => format!("{:.2} Hz", flanger_rate_hz(n)),
            2 => format!("{:.2} ms", flanger_delay_ms(n)),
            _ => format!("{:.0}%", n * 100.0),
        },
        FxType::TalkWah => {
            if param_idx == 3 {
                format!("{:+.1} st", jishyn_dsp::talk_wah_shift_st(n))
            } else {
                format!("{:.0}%", 100. * n)
            }
        }
        FxType::FreqShifter => match param_idx {
            0 => format_freq_shift_hz(freq_shift_coarse_hz(n)),
            1 => format_freq_shift_hz(freq_shift_fine_hz(n)),
            2 => format!("{:.0}%", n * 100.0),
            _ => format_hz(mb_xover_low_hz(n)),
        },
        FxType::Convolution => match param_idx {
            0 => format!("{:.0}%", conv_size_ratio(n) * 100.0),
            1 => format!("{:.0}%", conv_decay_pct(n)),
            2 => format!("{:.1} ms", conv_predelay_ms(n)),
            _ => format!("{:.0}%", n * 100.0),
        },
        FxType::MultibandComp
        | FxType::Comp
        | FxType::ParametricEq
        | FxType::Color
        | FxType::MultibandDist => String::new(),
    }
}

#[inline]
fn invert_monotone(target: f32, f: impl Fn(f32) -> f32) -> f32 {
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    if target <= f(lo) {
        return lo;
    }
    if target >= f(hi) {
        return hi;
    }
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if f(mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

#[inline]
fn strip_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let s_bytes = s.as_bytes();
    let suf_bytes = suffix.as_bytes();
    if s_bytes.len() < suf_bytes.len() {
        return None;
    }
    let split = s_bytes.len() - suf_bytes.len();
    if s.is_char_boundary(split) && s[split..].eq_ignore_ascii_case(suffix) {
        Some(s[..split].trim())
    } else {
        None
    }
}

#[inline]
fn parse_finite(s: &str) -> Option<f32> {
    let v = s.trim().parse::<f32>().ok()?;
    v.is_finite().then_some(v)
}

#[inline]
fn parse_pct(text: &str) -> Option<f32> {
    let t = text.trim();
    let num = strip_suffix_ci(t, "%").unwrap_or(t);
    parse_finite(num)
}

#[inline]
fn parse_db(text: &str) -> Option<f32> {
    let t = text.trim();
    let num = strip_suffix_ci(t, "db").unwrap_or(t);
    parse_finite(num)
}

#[inline]
fn parse_ms(text: &str) -> Option<f32> {
    let t = text.trim();
    let num = strip_suffix_ci(t, "ms").unwrap_or(t);
    parse_finite(num)
}

#[inline]
fn parse_hz(text: &str) -> Option<f32> {
    let t = text.trim();
    if let Some(khz) = strip_suffix_ci(t, "khz").or_else(|| strip_suffix_ci(t, "k")) {
        return parse_finite(khz).map(|v| v * 1000.0);
    }
    let hz = strip_suffix_ci(t, "hz").unwrap_or(t);
    parse_finite(hz)
}

#[inline]
fn parse_mult_x(text: &str) -> Option<f32> {
    let t = text.trim();
    let num = strip_suffix_ci(t, "x").unwrap_or(t);
    parse_finite(num)
}

#[inline]
fn parse_oct(text: &str) -> Option<f32> {
    let t = text.trim();
    let num = strip_suffix_ci(t, "oct").unwrap_or(t);
    parse_finite(num)
}

#[inline]
fn parse_deg(text: &str) -> Option<f32> {
    let t = text.trim();
    let num = t
        .strip_suffix('°')
        .map(str::trim)
        .or_else(|| strip_suffix_ci(t, "deg"))
        .unwrap_or(t);
    parse_finite(num)
}

fn parse_delay_sync(text: &str) -> Option<f32> {
    let t = text.trim();
    for (idx, label) in DELAY_SYNC_LABELS.iter().enumerate() {
        if t.eq_ignore_ascii_case(label) {
            return Some(((idx as f32) + 0.5) / DELAY_SYNC_LABELS.len() as f32);
        }
    }
    parse_finite(t).map(|v| v.clamp(0.0, 1.0))
}

fn parse_utility_pan(text: &str) -> Option<f32> {
    let t = text.trim();
    if t.eq_ignore_ascii_case("c") || t.eq_ignore_ascii_case("center") {
        return Some(0.5);
    }
    if let Some(num) = strip_suffix_ci(t, "l").and_then(parse_finite) {
        return Some((0.5 - num / 100.0).clamp(0.0, 1.0));
    }
    if let Some(num) = strip_suffix_ci(t, "r").and_then(parse_finite) {
        return Some((0.5 + num / 100.0).clamp(0.0, 1.0));
    }
    if t.len() > 1 && t.as_bytes()[0].eq_ignore_ascii_case(&b'l') {
        if let Some(num) = parse_finite(&t[1..]) {
            return Some((0.5 - num / 100.0).clamp(0.0, 1.0));
        }
    }
    if t.len() > 1 && t.as_bytes()[0].eq_ignore_ascii_case(&b'r') {
        if let Some(num) = parse_finite(&t[1..]) {
            return Some((0.5 + num / 100.0).clamp(0.0, 1.0));
        }
    }
    parse_finite(t).map(|v| (0.5 + v / 100.0).clamp(0.0, 1.0))
}

fn parse_tube_res_tune(text: &str) -> Option<f32> {
    let t = text.trim();
    let mut parts = t.split_whitespace();
    let note_tok = parts.next()?;
    let bytes = note_tok.as_bytes();
    let base = match bytes.first()?.to_ascii_uppercase() {
        b'C' => 0_i32,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        _ => return parse_finite(t).map(|v| v.clamp(0.0, 1.0)),
    };
    let mut idx = 1;
    let accidental = match bytes.get(idx) {
        Some(b'#') => {
            idx += 1;
            1
        }
        Some(b'b' | b'B') => {
            idx += 1;
            -1
        }
        _ => 0,
    };
    let octave: i32 = note_tok[idx..].parse().ok()?;
    let cents = if let Some(cents_tok) = parts.next() {
        let stripped = strip_suffix_ci(cents_tok, "c").unwrap_or(cents_tok);
        parse_finite(stripped)?
    } else {
        0.0
    };
    if parts.next().is_some() {
        return None;
    }
    let midi = ((octave + 1) * 12 + base + accidental) as f32 + cents / 100.0;
    Some(((midi - TUBE_RES_MIN_MIDI) / TUBE_RES_MIDI_SPAN).clamp(0.0, 1.0))
}

/// Exact inverse of [`format_fx_slot_param_value`], parsing host/user text back to normalized `0.0..=1.0`.
#[inline]
pub fn parse_fx_slot_param_value(
    fx_ty: FxType,
    is_eq: bool,
    mb_tab: u8,
    param_idx: usize,
    text: &str,
) -> Option<f32> {
    if fx_ty == FxType::MultibandComp {
        return Some(match param_idx {
            0 => jishyn_dsp::mb_comp_xover1_to_norm(parse_hz(text)?),
            1 => jishyn_dsp::mb_comp_xover2_to_norm(parse_hz(text)?),
            2 => jishyn_dsp::mb_comp_xover3_to_norm(parse_hz(text)?),
            3 | 11 => (parse_pct(text)? / 100.).clamp(0., 1.),
            _ => jishyn_dsp::curve_gain_to_norm(parse_db(text)?),
        });
    }
    if fx_ty == FxType::Comp {
        return Some(match param_idx {
            0 | 4 | 7 => jishyn_dsp::curve_gain_to_norm(parse_db(text)?),
            1 => jishyn_dsp::curve_attack_to_norm(parse_ms(text)?),
            2 => jishyn_dsp::curve_release_to_norm(parse_ms(text)?),
            6 => jishyn_dsp::curve_width_to_norm(parse_pct(text)?),
            8 => jishyn_dsp::curve_lookahead_to_norm(parse_ms(text)?),
            9 => jishyn_dsp::curve_sc_freq_to_norm(parse_hz(text)?),
            _ => (parse_pct(text)? / 100.).clamp(0., 1.),
        });
    }
    if fx_ty == FxType::ParametricEq {
        let t = text.trim();
        return Some(
            match param_idx {
                0 => parse_pct(t)? / 400. + 0.5,
                1 => parse_db(t)? / 48. + 0.5,
                2 => parse_pct(t)? / 100.,
                i if i % 3 == 0 => {
                    jishyn_dsp::eq_freq_norm(parse_hz(t).filter(|v| v.is_finite() && *v > 0.)?)
                }
                i if i % 3 == 1 => parse_db(t)? / 60. + 0.5,
                _ => jishyn_dsp::eq_q_norm(parse_finite(t).filter(|&v| v > 0.)?),
            }
            .clamp(0., 1.),
        );
    }
    if fx_ty == FxType::Color {
        let t = text.trim();
        return Some(
            match param_idx {
                2 | 10 | 11 if t.eq_ignore_ascii_case("OFF") => 0.,
                2 => parse_db(t)? / 72. + 1.,
                7 => parse_pct(t)? / 200. + 0.5,
                8 | 9 => {
                    parse_finite(strip_suffix_ci(t, "st").unwrap_or(t))?
                        / if param_idx == 8 { 48. } else { 24. }
                        + 0.5
                }
                10 | 11 => jishyn_dsp::color_rack_split_norm(param_idx == 11, parse_hz(t)?),
                12 => parse_db(t)? / 48. + 0.5,
                _ => parse_pct(t)? / 100.,
            }
            .clamp(0., 1.),
        );
    }
    if fx_ty == FxType::MultibandDist {
        return if mb_tab == 0 || mb_tab == 4 {
            match param_idx {
                0 => parse_hz(text).map(|hz| invert_monotone(hz, mb_xover_low_hz)),
                1 => parse_hz(text).map(|hz| invert_monotone(hz, mb_xover_high_hz)),
                2 => parse_db(text).map(|db| ((db + 18.0) / 36.0).clamp(0.0, 1.0)),
                _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
            }
        } else {
            match param_idx {
                0 => {
                    if strip_suffix_ci(text.trim(), "%").is_some() {
                        parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0))
                    } else {
                        parse_db(text).map(|db| (db / DISTORTION_DRIVE_MAX_DB).clamp(0.0, 1.0))
                    }
                }
                3 => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
                1 => parse_pct(text).map(|p| (p / 200.0 + 0.5).clamp(0.0, 1.0)),
                _ => parse_db(text).map(|db| ((db + 24.0) / 36.0).clamp(0.0, 1.0)),
            }
        };
    }

    if is_eq {
        if fx_ty == FxType::TubeResonator {
            return match param_idx {
                0 => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
                1 => parse_hz(text).map(|hz| invert_monotone(hz, tube_res_lfo_rate_hz)),
                2 => parse_ms(text).map(|ms| invert_monotone(ms, tube_res_decay_ms)),
                _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
            };
        }
        if fx_ty == FxType::Ott {
            return match param_idx {
                0 | 1 => parse_pct(text).map(|p| (p / 200.0).clamp(0.0, 1.0)),
                2 | 3 => parse_db(text).map(|db| ((db + 18.0) / 36.0).clamp(0.0, 1.0)),
                _ => None,
            };
        }
        if fx_ty == FxType::Limiter {
            return match param_idx {
                0 => parse_ms(text).map(|ms| invert_monotone(ms, limiter_release_ms)),
                _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
            };
        }
        if fx_ty == FxType::Flanger {
            return match param_idx {
                0 => parse_pct(text).map(|p| (((p / 100.0) / 0.99 + 1.0) * 0.5).clamp(0.0, 1.0)),
                1 => parse_deg(text).map(|d| (d / 180.0).clamp(0.0, 1.0)),
                2 => parse_hz(text).map(|hz| invert_monotone(hz, fx_low_cut_hz)),
                _ => parse_hz(text).map(|hz| invert_monotone(hz, fx_high_cut_hz)),
            };
        }
        if fx_ty == FxType::Phaser {
            return match param_idx {
                0 => parse_pct(text).map(|p| (((p / 100.0) / 0.95 + 1.0) * 0.5).clamp(0.0, 1.0)),
                1 => parse_deg(text).map(|d| (d / 180.0).clamp(0.0, 1.0)),
                2 => parse_hz(text).map(|hz| invert_monotone(hz, fx_low_cut_hz)),
                _ => parse_hz(text).map(|hz| invert_monotone(hz, fx_high_cut_hz)),
            };
        }
        if fx_ty == FxType::Chorus {
            return match param_idx {
                0 => parse_ms(text).map(chorus_delay_ms_to_norm),
                1 => parse_pct(text).map(|p| (p / 95.0).clamp(0.0, 1.0)),
                2 => parse_hz(text).map(|hz| invert_monotone(hz, fx_low_cut_hz)),
                _ => parse_hz(text).map(|hz| invert_monotone(hz, fx_high_cut_hz)),
            };
        }
        if fx_ty == FxType::Filter {
            return parse_hz(text).map(|hz| invert_monotone(hz, cutoff_norm_to_hz));
        }
        if fx_ty == FxType::FreqShifter {
            return parse_hz(text).map(mb_xover_high_norm);
        }
        if fx_ty == FxType::TalkWah {
            return if param_idx == 0 {
                parse_mult_x(text).map(jishyn_dsp::talk_wah_peak_scale_to_norm)
            } else {
                parse_db(text).map(|db| (db / 24.).clamp(0., 1.))
            };
        }
        if fx_ty == FxType::Convolution {
            return match param_idx {
                0 => parse_hz(text).map(|hz| invert_monotone(hz, fx_low_cut_hz)),
                1 => {
                    if text.trim().eq_ignore_ascii_case("off") {
                        Some(1.0)
                    } else {
                        parse_hz(text).map(|hz| invert_monotone(hz, fx_high_cut_hz))
                    }
                }
                2 => parse_pct(text).map(|p| (p / 200.0).clamp(0.0, 1.0)),
                _ => parse_db(text).map(conv_ir_gain_db_to_norm),
            };
        }
        return match param_idx {
            0 => parse_hz(text).map(|hz| invert_monotone(hz, fx_low_cut_hz)),
            1 => parse_hz(text).map(|hz| invert_monotone(hz, fx_high_cut_hz)),
            2 => match fx_ty {
                FxType::Reverb => parse_ms(text).map(|ms| (ms / 250.0).clamp(0.0, 1.0)),
                _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
            },
            _ => parse_pct(text).map(|p| (p / 200.0).clamp(0.0, 1.0)),
        };
    }

    match fx_ty {
        FxType::Off => parse_finite(text).map(|v| v.clamp(0.0, 1.0)),
        FxType::Ott => {
            if mb_tab == 1 {
                match param_idx {
                    0 => parse_db(text).map(|db| ((db + 18.0) / 36.0).clamp(0.0, 1.0)),
                    1 => parse_ms(text).map(|ms| (ms / 5.0).clamp(0.0, 1.0)),
                    _ => None,
                }
            } else {
                match param_idx {
                    0 => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
                    1 => parse_mult_x(text).map(ott_time_scale_to_norm),
                    2 | 3 => parse_db(text).map(|db| ((db + 18.0) / 36.0).clamp(0.0, 1.0)),
                    _ => None,
                }
            }
        }
        FxType::Distortion => match param_idx {
            0 | 2 => parse_pct(text).map(|p| (p / 200.0 + 0.5).clamp(0.0, 1.0)),
            1 => {
                if strip_suffix_ci(text.trim(), "%").is_some() {
                    parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0))
                } else {
                    parse_db(text).map(|db| (db / DISTORTION_DRIVE_MAX_DB).clamp(0.0, 1.0))
                }
            }
            3 => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
            _ => None,
        },
        FxType::Chorus => match param_idx {
            0 => {
                let t = text.trim();
                for (idx, label) in CHORUS_SYNC_LABELS.iter().enumerate() {
                    if t.eq_ignore_ascii_case(label) {
                        return Some(((idx as f32) + 0.5) / CHORUS_SYNC_LABELS.len() as f32);
                    }
                }
                parse_hz(text).map(|hz| (hz / 10.0).clamp(0.0, 1.0).sqrt())
            }
            2 => parse_ms(text).map(chorus_delay_ms_to_norm),
            _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        },
        FxType::Delay => match param_idx {
            0 => parse_delay_sync(text),
            _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        },
        FxType::Reverb => {
            if mb_tab == 1 {
                match param_idx {
                    0..=2 => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
                    _ => parse_hz(text).map(|hz| invert_monotone(hz, fx_high_cut_hz)),
                }
            } else {
                match param_idx {
                    0 => parse_reverb_decay_secs(text),
                    _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
                }
            }
        }
        FxType::JSatClipper => match param_idx {
            0 => parse_db(text).map(|db| (db / 24.0).clamp(0.0, 1.0)),
            1 => parse_db(text).map(|db| ((db + 18.0) / 18.0).clamp(0.0, 1.0)),
            _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        },
        FxType::Filter => match param_idx {
            0 => parse_hz(text).map(|hz| invert_monotone(hz, cutoff_norm_to_hz)),
            2 => {
                if strip_suffix_ci(text.trim(), "%").is_some() {
                    parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0))
                } else {
                    parse_db(text)
                        .map(|db| ((10.0_f32.powf(db * 0.05) - 1.0) / 3.0).clamp(0.0, 1.0))
                }
            }
            _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        },
        FxType::Phaser => match param_idx {
            0 => parse_hz(text).map(|hz| invert_monotone(hz, phaser_rate_hz)),
            2 => parse_hz(text).map(|hz| invert_monotone(hz, phaser_freq_hz)),
            _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        },
        FxType::Diopser => match param_idx {
            0 => parse_hz(text).map(|hz| invert_monotone(hz, diopser_freq_hz)),
            _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        },
        FxType::TubeResonator => match param_idx {
            0 => parse_tube_res_tune(text),
            1 => parse_hz(text).map(|hz| invert_monotone(hz, tube_res_flt_freq_hz)),
            2 => parse_oct(text).map(|oct| ((oct - 0.5) / 8.5).clamp(0.0, 1.0)),
            _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        },
        FxType::Utility => match param_idx {
            0 => parse_pct(text).map(|p| invert_monotone(p / 100.0, utility_width_from_norm)),
            1 => parse_utility_pan(text),
            2 => parse_db(text).map(|db| invert_monotone(db, utility_gain_db_from_norm)),
            _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        },
        FxType::Limiter => match param_idx {
            0 => parse_db(text).map(|db| (db / 24.0).clamp(0.0, 1.0)),
            1 => parse_db(text).map(|db| ((db + 18.0) / 18.0).clamp(0.0, 1.0)),
            2 => {
                if text.to_ascii_lowercase().contains("clip") {
                    Some(0.0)
                } else {
                    parse_ms(text).map(|ms| invert_monotone(ms, limiter_lookahead_ms))
                }
            }
            _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        },
        FxType::Flanger => match param_idx {
            0 => parse_hz(text).map(|hz| invert_monotone(hz, flanger_rate_hz)),
            2 => parse_ms(text).map(|ms| invert_monotone(ms, flanger_delay_ms)),
            _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        },
        FxType::TalkWah => {
            if param_idx == 3 {
                parse_finite(strip_suffix_ci(text.trim(), "st").unwrap_or(text))
                    .map(|st| ((st + 12.) / 24.).clamp(0., 1.))
            } else {
                parse_pct(text).map(|pct| (pct / 100.).clamp(0., 1.))
            }
        }
        FxType::FreqShifter => match param_idx {
            0 => parse_freq_shift_hz(text).map(freq_shift_coarse_norm),
            1 => parse_freq_shift_hz(text).map(freq_shift_fine_norm),
            2 => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
            _ => parse_hz(text).map(mb_xover_low_norm),
        },
        FxType::Convolution => match param_idx {
            0 => parse_pct(text).map(|p| conv_size_ratio_to_norm(p / 100.0)),
            1 => parse_pct(text).map(conv_decay_pct_to_norm),
            2 => parse_ms(text).map(conv_predelay_ms_to_norm),
            _ => parse_pct(text).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        },
        FxType::MultibandComp
        | FxType::Comp
        | FxType::ParametricEq
        | FxType::Color
        | FxType::MultibandDist => None,
    }
}

/// Shared `nih_plug` `with_value_to_string` closure for any normalized FX parameter.
pub fn fx_slot_param_v2s(
    fx_ty: FxType,
    is_eq: bool,
    mb_tab: u8,
    param_idx: usize,
) -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(move |v: f32| format_fx_slot_param_value(fx_ty, is_eq, mb_tab, param_idx, v))
}

/// Shared `nih_plug` `with_string_to_value` closure matching [`fx_slot_param_v2s`].
pub fn fx_slot_param_s2v(
    fx_ty: FxType,
    is_eq: bool,
    mb_tab: u8,
    param_idx: usize,
) -> Arc<dyn Fn(&str) -> Option<f32> + Send + Sync> {
    Arc::new(move |s: &str| parse_fx_slot_param_value(fx_ty, is_eq, mb_tab, param_idx, s))
}

/// Builds a normalized `0.0..=1.0` `FloatParam` wired with matching `value_to_string` and
/// `string_to_value` conversions so CLAP/VST3 text roundtrips (`param-conversions`) always succeed.
pub fn fx_slot_float_param(
    name: impl Into<String>,
    default: f32,
    fx_ty: FxType,
    is_eq: bool,
    mb_tab: u8,
    param_idx: usize,
) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_value_to_string(fx_slot_param_v2s(fx_ty, is_eq, mb_tab, param_idx))
        .with_string_to_value(fx_slot_param_s2v(fx_ty, is_eq, mb_tab, param_idx))
}

/// Mirrors `clap-validator`'s `param-conversions` check across every parameter of a `Params` struct.
pub fn assert_all_params_text_roundtrip<P: Params>(params: &P) {
    for (id, ptr, _) in params.param_map() {
        for step in 0..=20 {
            let norm = step as f32 / 20.0;
            // SAFETY: `ptr` comes directly from `params.param_map()` and remains alive for `params`.
            let text = unsafe { ptr.normalized_value_to_string(norm, true) };
            let parsed = unsafe { ptr.string_to_normalized_value(&text) };
            assert!(
                parsed.is_some(),
                "param '{id}' failed text_to_value roundtrip: norm={norm:.3} -> '{text}' -> None"
            );
        }
    }
}

/// Attach the DSP mapping and its inverse together to a normalized parameter.
macro_rules! curve_formatter {
    ($name:ident, $inverse:ident, $parse:ident, $fmt:literal) => {
        pub fn $name(param: FloatParam) -> FloatParam {
            param
                .with_value_to_string(Arc::new(|v| format!($fmt, jishyn_dsp::$name(v))))
                .with_string_to_value(Arc::new(|s| {
                    $parse(s)
                        .filter(|v| v.is_finite())
                        .map(jishyn_dsp::$inverse)
                }))
        }
    };
}

curve_formatter!(curve_gain_db, curve_gain_to_norm, parse_db, "{:+.2} dB");
curve_formatter!(curve_attack_ms, curve_attack_to_norm, parse_ms, "{:.3} ms");
curve_formatter!(
    curve_release_ms,
    curve_release_to_norm,
    parse_ms,
    "{:.2} ms"
);
curve_formatter!(
    curve_lookahead_ms,
    curve_lookahead_to_norm,
    parse_ms,
    "{:.2} ms"
);
curve_formatter!(
    curve_sc_freq_hz,
    curve_sc_freq_to_norm,
    parse_hz,
    "{:.1} Hz"
);
curve_formatter!(curve_width_pct, curve_width_to_norm, parse_pct, "{:.1}%");
curve_formatter!(
    mb_comp_xover1_hz,
    mb_comp_xover1_to_norm,
    parse_hz,
    "{:.1} Hz"
);
curve_formatter!(
    mb_comp_xover2_hz,
    mb_comp_xover2_to_norm,
    parse_hz,
    "{:.1} Hz"
);
curve_formatter!(
    mb_comp_xover3_hz,
    mb_comp_xover3_to_norm,
    parse_hz,
    "{:.1} Hz"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_parameter_roundtrips() {
        use nih_plug::prelude::Param;
        for attach in [
            curve_gain_db,
            curve_attack_ms,
            curve_release_ms,
            curve_lookahead_ms,
            curve_sc_freq_hz,
            curve_width_pct,
            mb_comp_xover1_hz,
            mb_comp_xover2_hz,
            mb_comp_xover3_hz,
        ] {
            let param = attach(FloatParam::new(
                "Curve",
                0.5,
                FloatRange::Linear { min: 0., max: 1. },
            ));
            for i in 0..=100 {
                let norm = i as f32 / 100.;
                let text = param.normalized_value_to_string(norm, true);
                let parsed = param.string_to_normalized_value(&text).unwrap();
                assert!(
                    (parsed - norm).abs() < 0.001,
                    "{norm} -> {text} -> {parsed}"
                );
            }
            assert_eq!(param.string_to_normalized_value("NaN"), None);
        }
    }

    #[test]
    fn eq_log_controls_reject_nonpositive_values() {
        let parse =
            |index, text| parse_fx_slot_param_value(FxType::ParametricEq, false, 0, index, text);
        for text in ["-10", "0", "-1 kHz", "0 Hz", "3e38 kHz"] {
            assert_eq!(parse(3, text), None);
        }
        for text in ["-1", "0"] {
            assert_eq!(parse(5, text), None);
        }
        assert_eq!(parse(3, "10 Hz"), Some(0.));
        assert_eq!(parse(5, "0.1"), Some(0.));
    }

    #[test]
    fn fx_filter_scream_reads_percent_while_synth_filter_drive_reads_db() {
        assert_eq!(
            format_fx_filter_drive_value(FilterMode::Scream, 0.5, true),
            "50%"
        );
        assert_eq!(
            format_fx_filter_drive_value(FilterMode::Scream, 1.0, true),
            "100%"
        );
        assert_eq!(
            format_fx_filter_drive_value(FilterMode::TalkWah, 0.5, true),
            "50%"
        );
        assert_eq!(
            format_fx_filter_drive_value(FilterMode::Lp, 1.0, true),
            "+12.0 dB"
        );
        assert_eq!(
            format_filter_drive_value(FilterMode::Scream, 1.0, true),
            "+18.0 dB"
        );
    }

    #[test]
    fn ott_lookahead_roundtrip() {
        for (norm, text) in [(0.0, "0.0 ms"), (0.5, "2.5 ms"), (1.0, "5.0 ms")] {
            assert_eq!(
                format_fx_slot_param_value(FxType::Ott, false, 1, 1, norm),
                text
            );
            assert_eq!(
                parse_fx_slot_param_value(FxType::Ott, false, 1, 1, text),
                Some(norm)
            );
        }
    }

    #[test]
    fn all_fx_slot_formatters_roundtrip_parse() {
        let all_fx = [
            FxType::Ott,
            FxType::Distortion,
            FxType::Chorus,
            FxType::Delay,
            FxType::Reverb,
            FxType::JSatClipper,
            FxType::Filter,
            FxType::Phaser,
            FxType::Diopser,
            FxType::TubeResonator,
            FxType::Utility,
            FxType::Limiter,
            FxType::Flanger,
            FxType::FreqShifter,
            FxType::TalkWah,
            FxType::MultibandDist,
        ];

        for fx_ty in all_fx {
            let tab_cases: &[(bool, u8)] = match fx_ty {
                FxType::MultibandDist => &[(false, 0), (false, 1), (false, 4)],
                FxType::Reverb => &[(false, 0), (false, 1), (true, 0)],
                _ => &[(false, 0), (true, 0)],
            };
            for &(is_eq, mb_tab) in tab_cases {
                for param_idx in 0..4 {
                    for step in 0..=100 {
                        let norm = step as f32 / 100.0;
                        let formatted =
                            format_fx_slot_param_value(fx_ty, is_eq, mb_tab, param_idx, norm);
                        assert!(
                            !formatted.is_empty(),
                            "empty formatted value for {fx_ty:?} eq={is_eq} tab={mb_tab} p={param_idx}"
                        );
                        let parsed = parse_fx_slot_param_value(
                            fx_ty,
                            is_eq,
                            mb_tab,
                            param_idx,
                            &formatted,
                        )
                        .unwrap_or_else(|| {
                            panic!(
                                "failed to parse '{formatted}' for {fx_ty:?} eq={is_eq} tab={mb_tab} p={param_idx} (norm={norm})"
                            )
                        });
                        assert!(
                            (0.0..=1.0).contains(&parsed),
                            "parsed {parsed} out of range for '{formatted}'"
                        );
                        // Re-formatting the parsed value should match the original display text
                        // (allowing tiny 1-ULP rounding boundary tolerance on quantized displays).
                        let reformatted =
                            format_fx_slot_param_value(fx_ty, is_eq, mb_tab, param_idx, parsed);
                        if reformatted != formatted {
                            assert!(
                                (parsed - norm).abs() < 0.03,
                                "roundtrip drift too large for {fx_ty:?} eq={is_eq} tab={mb_tab} p={param_idx}: norm={norm} -> '{formatted}' -> {parsed} -> '{reformatted}'"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn drive_db_formatters_and_pct_fallback_parse() {
        assert_eq!(format_drive_db(-0.01), "+0.0 dB");
        assert_eq!(format_drive_db(0.0), "+0.0 dB");
        assert_eq!(format_drive_db(36.0), "+36.0 dB");

        assert_eq!(
            format_distortion_drive_value(DistortionMode::ClassicA, 0.5),
            "+18.0 dB"
        );
        assert_eq!(
            format_distortion_drive_value(DistortionMode::Crush, 0.5),
            "50%"
        );
        assert_eq!(
            format_insert_drive_value(InsertMode::ClassicA, 0.25),
            "+9.0 dB"
        );
        assert_eq!(format_insert_drive_value(InsertMode::Bitcrush, 0.25), "25%");
        assert_eq!(format_insert_drive_value(InsertMode::Off, 0.25), "25%");

        assert_eq!(
            format_filter_drive_value(FilterMode::Lp, 1.0, true),
            "+12.0 dB"
        );
        assert_eq!(
            format_filter_drive_value(FilterMode::Scream, 1.0, true),
            "+18.0 dB"
        );
        assert_eq!(
            format_filter_drive_value(FilterMode::Scream, 0.5, false),
            "50%"
        );

        assert_eq!(format_osc_warp_value(WarpMode::Tube, 0.5, false), "50%");
        assert_eq!(format_osc_warp_value(WarpMode::Tube, 0.5, true), "+18.0 dB");
        assert_eq!(format_osc_warp_value(WarpMode::Bitcrush, 0.5, true), "50%");
        assert_eq!(format_osc_warp_value(WarpMode::Fm1, 0.5, true), "50%");

        // `%` fallback parsing on dB-formatted drive slots
        assert!(
            (parse_fx_slot_param_value(FxType::Distortion, false, 0, 1, "50%").unwrap() - 0.5)
                .abs()
                < 1e-5
        );
        assert!(
            (parse_fx_slot_param_value(FxType::MultibandDist, false, 1, 0, "50%").unwrap() - 0.5)
                .abs()
                < 1e-5
        );
        assert!(
            (parse_fx_slot_param_value(FxType::Filter, false, 0, 2, "50%").unwrap() - 0.5).abs()
                < 1e-5
        );
    }

    #[test]
    fn color_text_roundtrips() {
        for i in 0..13 {
            for v in [0., 0.1, 0.3, 0.5, 0.9, 1.] {
                let text = format_fx_slot_param_value(FxType::Color, false, 0, i, v);
                if matches!(i, 2 | 10 | 11) && v == 0. {
                    assert_eq!(text, "OFF");
                }
                let parsed = parse_fx_slot_param_value(FxType::Color, false, 0, i, &text).unwrap();
                assert!((parsed - v).abs() < 0.003, "{i} {v} {text} {parsed}");
            }
        }
    }
}
