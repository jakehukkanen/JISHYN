//! Legacy `v1` and distortion-slot parameter migration helpers for `JishynPatch`.

use std::collections::BTreeMap;

use jishyn_dsp::{ModDestination, ModMatrixState};
use nih_plug::params::internals::ParamPtr;

use super::JishynPatch;
use crate::FilterModeParam;
use nih_plug::prelude::{EnumParam, Param};

#[inline]
fn clamp_finite_norm(norm: f32, ptr: ParamPtr) -> f32 {
    if norm.is_finite() {
        norm.clamp(0.0, 1.0)
    } else {
        // SAFETY: Caller passes valid `ParamPtr` from a live `JishynPluginParams`.
        unsafe { ptr.default_normalized_value() }
    }
}

#[inline]
fn enum_name_alias<'a>(version: u32, id: &str, name: &'a str) -> &'a str {
    if version < 3 && id.starts_with("wt_select_") && name == "Basic Shapes" {
        "Basic Shapes Interp"
    } else if name == "Sub" && (id.ends_with("_direct") || id == "f1_out_bus" || id == "f2_out_bus")
    {
        "Bus C"
    } else if id == "fx_bus_topo" {
        match name {
            "Parallel (A | B)" => "Parallel (A | B | C)",
            "Serial (A -> B)" => "Serial (A -> B | C)",
            _ => name,
        }
    } else if id.starts_with("ins_mode_") {
        match name {
            "Tube -> Mech" => "T -> M",
            "Mech -> Tube" => "M -> T",
            "Sine Shaper" => "Sine",
            "Bitcrush" => "Crush",
            "Linear Fold" => "Lin Fold",
            "Sine Fold" => "Sin Fold",
            _ => name,
        }
    } else if id.starts_with("ins_pos_") {
        match name {
            "Pre-F1" => "| F1",
            "Between F1->F2" => "F1 | F2",
            "Post-F2" | "F2 |" | "   | F2" | "        | F2" => "| F2",
            _ => name,
        }
    } else if (id.starts_with("warp_mode_") || id.starts_with("warp2_mode_")) && name == "None" {
        "Off"
    } else {
        name
    }
}

/// Maps `version < 2` normalized enum floats whose variant count expanded in newer builds.
fn migrate_legacy_v1_enum_norm(
    id: &str,
    raw_norm: f32,
    params: &BTreeMap<String, f32>,
    ptr: ParamPtr,
) -> Option<f32> {
    let old_steps = if id.starts_with("fx_type_") || id.starts_with("bus_b_fx_type_") {
        if params.contains_key("fx_tr_flt_1") {
            Some(10usize)
        } else if params.contains_key("fx_diop_s_1") {
            // `v0.1` / `v0.1.1`: 10 FxType variants (Empty..=Dispersion).
            Some(9)
        } else if params.contains_key("flt_slope_1") {
            Some(8)
        } else {
            Some(7)
        }
    } else if matches!(id, "flt_mode_1" | "flt_mode_2") || id.contains("fx_flt_m_") {
        // Normalized v1 values predate Talk-Wah. Slopes arrived with three more modes.
        Some(if params.contains_key("flt_slope_1") {
            14
        } else {
            11
        })
    } else if id.starts_with("ms_sync_") {
        // `v1` presets stored 4 variants (Free, Straight, Triplet, Dotted) -> 3 steps.
        Some(3)
    } else {
        None
    }?;

    let old_idx = (raw_norm * old_steps as f32)
        .round()
        .clamp(0.0, old_steps as f32);
    // SAFETY: Caller passes valid `ParamPtr` from a live `JishynPluginParams`.
    Some(clamp_finite_norm(
        unsafe { ptr.preview_normalized(old_idx) },
        ptr,
    ))
}

fn legacy_distortion_slot_keys(id: &str) -> Option<(String, String, String)> {
    if let Some(suffix) = id
        .strip_prefix("bus_b_fx_dist_m_")
        .or_else(|| id.strip_prefix("bus_b_fx_p1_"))
    {
        Some((
            format!("bus_b_fx_type_{suffix}"),
            format!("bus_b_fx_dist_m_{suffix}"),
            format!("bus_b_fx_p1_{suffix}"),
        ))
    } else {
        id.strip_prefix("fx_dist_m_")
            .or_else(|| id.strip_prefix("fx_p1_"))
            .map(|suffix| {
                (
                    format!("fx_type_{suffix}"),
                    format!("fx_dist_m_{suffix}"),
                    format!("fx_p1_{suffix}"),
                )
            })
    }
}

fn is_legacy_distortion_slot(patch: &JishynPatch, type_id: &str, dist_m_id: &str) -> bool {
    if patch.enum_names.contains_key(dist_m_id)
        || patch.plain_params.contains_key(dist_m_id)
        || patch.params.contains_key(dist_m_id)
    {
        return false;
    }
    if patch
        .enum_names
        .get(type_id)
        .is_some_and(|n| n.eq_ignore_ascii_case("Distortion"))
    {
        return true;
    }
    if patch
        .plain_params
        .get(type_id)
        .is_some_and(|v| v.is_finite() && v.round() as i32 == 2)
    {
        return true;
    }
    if let Some(&raw_norm) = patch.params.get(type_id) {
        if raw_norm.is_finite() {
            let n = raw_norm.clamp(0.0, 1.0);
            let old_steps = if patch.params.contains_key("fx_tr_flt_1") {
                10.0
            } else if patch.params.contains_key("fx_diop_s_1") {
                9.0
            } else if patch.params.contains_key("flt_slope_1") {
                8.0
            } else if patch.version < 2 {
                7.0
            } else {
                12.0
            };
            return (n * old_steps).round() as i32 == 2;
        }
    }
    false
}

#[inline]
fn migrate_plain_enum_index(version: u32, id: &str, plain: f32) -> f32 {
    let idx = plain.round();
    if version < 3 && id.starts_with("wt_select_") && (0.0..=4.0).contains(&idx) {
        idx + 1.0
    } else {
        idx
    }
}

#[derive(Debug, Clone, Copy)]
struct LegacyOscWarpState {
    warp1_mode_idx: usize,
    warp1_amt: f32,
    warp2_mode_idx: usize,
    warp2_amt: f32,
    swapped: bool,
}

fn parse_osc_suffix(id: &str) -> Option<(&'static str, usize)> {
    for prefix in ["warp_mode_", "warp_amt_", "warp2_mode_", "mod_depth_"] {
        if let Some(rest) = id.strip_prefix(prefix) {
            if let Ok(osc_num) = rest.parse::<usize>() {
                if (1..=4).contains(&osc_num) {
                    return Some((prefix, osc_num));
                }
            }
        }
    }
    None
}

fn legacy_osc_warp_state(patch: &JishynPatch, osc_num: usize) -> LegacyOscWarpState {
    let warp_mode_id = format!("warp_mode_{osc_num}");
    let warp_amt_id = format!("warp_amt_{osc_num}");
    let mod_src_id = format!("mod_src_{osc_num}");
    let mod_type_id = format!("mod_type_{osc_num}");
    let mod_depth_id = format!("mod_depth_{osc_num}");
    let mod_order_id = format!("mod_order_{osc_num}");

    let legacy_warp_mode_idx = if let Some(name) = patch.enum_names.get(&warp_mode_id) {
        match name.as_str() {
            "B-" => 1,
            "B+" => 2,
            "SP" => 3,
            _ => 0,
        }
    } else if let Some(&plain) = patch.plain_params.get(&warp_mode_id) {
        if plain.is_finite() {
            (plain.round().max(0.0) as usize).min(3)
        } else {
            0
        }
    } else if let Some(&norm) = patch.params.get(&warp_mode_id) {
        if norm.is_finite() {
            (norm.clamp(0.0, 1.0) * 3.0).round() as usize
        } else {
            0
        }
    } else {
        0
    };

    let legacy_warp_amt = patch
        .plain_params
        .get(&warp_amt_id)
        .or_else(|| patch.params.get(&warp_amt_id))
        .copied()
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);

    let legacy_mod_src_idx = if let Some(name) = patch.enum_names.get(&mod_src_id) {
        match name.as_str() {
            "Osc 1" => 1,
            "Osc 2" => 2,
            "Osc 3" => 3,
            "Osc 4" => 4,
            _ => 0,
        }
    } else if let Some(&plain) = patch.plain_params.get(&mod_src_id) {
        if plain.is_finite() {
            (plain.round().max(0.0) as usize).min(4)
        } else {
            0
        }
    } else if let Some(&norm) = patch.params.get(&mod_src_id) {
        if norm.is_finite() {
            (norm.clamp(0.0, 1.0) * 4.0).round() as usize
        } else {
            0
        }
    } else {
        0
    };

    let legacy_mod_is_rm = if let Some(name) = patch.enum_names.get(&mod_type_id) {
        name == "RM"
    } else if let Some(&plain) = patch.plain_params.get(&mod_type_id) {
        plain.is_finite() && plain.round() >= 1.0
    } else if let Some(&norm) = patch.params.get(&mod_type_id) {
        norm.is_finite() && norm >= 0.5
    } else {
        false
    };

    let legacy_mod_mode_idx = if legacy_mod_src_idx == 0 {
        0
    } else if legacy_mod_is_rm {
        7 + legacy_mod_src_idx
    } else {
        3 + legacy_mod_src_idx
    };

    let legacy_mod_depth = patch
        .plain_params
        .get(&mod_depth_id)
        .or_else(|| patch.params.get(&mod_depth_id))
        .copied()
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);

    let legacy_is_pm_then_warp = if let Some(name) = patch.enum_names.get(&mod_order_id) {
        !matches!(name.as_str(), "W>PM" | "W>FM")
    } else if let Some(&plain) = patch.plain_params.get(&mod_order_id) {
        !plain.is_finite() || plain.round() < 0.5
    } else if let Some(&norm) = patch.params.get(&mod_order_id) {
        !norm.is_finite() || norm < 0.5
    } else {
        true
    };

    let swapped = legacy_is_pm_then_warp && legacy_warp_mode_idx != 0 && legacy_mod_mode_idx != 0;
    if swapped {
        LegacyOscWarpState {
            warp1_mode_idx: legacy_mod_mode_idx,
            warp1_amt: legacy_mod_depth,
            warp2_mode_idx: legacy_warp_mode_idx,
            warp2_amt: legacy_warp_amt,
            swapped: true,
        }
    } else {
        LegacyOscWarpState {
            warp1_mode_idx: legacy_warp_mode_idx,
            warp1_amt: legacy_warp_amt,
            warp2_mode_idx: legacy_mod_mode_idx,
            warp2_amt: legacy_mod_depth,
            swapped: false,
        }
    }
}

fn fx_slot_prefix(bus_idx: usize) -> &'static str {
    match bus_idx {
        1 => "bus_b_",
        2 => "bus_c_",
        _ => "",
    }
}

fn parse_legacy_fx_param_key(id: &str) -> Option<(usize, &'static str, &str)> {
    let (bus_idx, rest) = if let Some(r) = id.strip_prefix("bus_b_") {
        (1, r)
    } else if let Some(r) = id.strip_prefix("bus_c_") {
        (2, r)
    } else {
        (0, id)
    };
    for field in [
        "fx_p1_", "fx_p2_", "fx_p3_", "fx_p5_", "fx_p6_", "fx_p7_", "fx_p8_", "fx_p9_", "fx_p10_",
        "fx_p11_", "fx_p12_",
    ] {
        if let Some(suffix) = rest.strip_prefix(field) {
            return Some((bus_idx, field, suffix));
        }
    }
    None
}

fn is_legacy_fx_slot_of_type(
    patch: &JishynPatch,
    bus_idx: usize,
    suffix: &str,
    name: &str,
    type_index: i32,
) -> bool {
    let type_id = format!("{}fx_type_{suffix}", fx_slot_prefix(bus_idx));
    if let Some(n) = patch.enum_names.get(&type_id) {
        return n.eq_ignore_ascii_case(name);
    }
    if let Some(&v) = patch.plain_params.get(&type_id) {
        if v.is_finite() {
            return v.round() as i32 == type_index;
        }
    }
    if let Some(&raw_norm) = patch.params.get(&type_id) {
        if raw_norm.is_finite() {
            let n = raw_norm.clamp(0.0, 1.0);
            let old_steps = if patch.version < 2 {
                if patch.params.contains_key("fx_tr_flt_1") {
                    10.0
                } else if patch.params.contains_key("fx_diop_s_1") {
                    9.0
                } else if patch.params.contains_key("flt_slope_1") {
                    8.0
                } else {
                    7.0
                }
            } else {
                14.0
            };
            return (n * old_steps).round() as i32 == type_index;
        }
    }
    false
}

fn is_legacy_chorus_slot(patch: &JishynPatch, bus_idx: usize, suffix: &str) -> bool {
    is_legacy_fx_slot_of_type(patch, bus_idx, suffix, "Chorus", 3)
}

fn is_legacy_phaser_slot(patch: &JishynPatch, bus_idx: usize, suffix: &str) -> bool {
    is_legacy_fx_slot_of_type(patch, bus_idx, suffix, "Phaser", 8)
}

fn is_legacy_reverb_slot(patch: &JishynPatch, bus_idx: usize, suffix: &str) -> bool {
    is_legacy_fx_slot_of_type(patch, bus_idx, suffix, "Reverb", 5)
}

// v1 uses feature markers to distinguish the original seven through ten steps.
fn fx_type_steps(version: u32) -> f32 {
    match version {
        0..=14 => 17.,
        15..=16 => 18.,
        17 => 19.,
        18 => 20.,
        _ => (jishyn_dsp::FxType::ALL.len() - 1) as f32,
    }
}

fn is_legacy_limiter_slot(patch: &JishynPatch, bus_idx: usize, suffix: &str) -> bool {
    let type_id = format!("{}fx_type_{suffix}", fx_slot_prefix(bus_idx));
    if patch.version >= 2
        && !patch.enum_names.contains_key(&type_id)
        && !patch.plain_params.contains_key(&type_id)
    {
        // Match normalized FX type decoding in resolve_patch_param_norm.
        let steps = fx_type_steps(patch.version);
        return patch
            .params
            .get(&type_id)
            .is_some_and(|n| (n * steps).round() == 12.);
    }
    is_legacy_fx_slot_of_type(patch, bus_idx, suffix, "Limiter", 12)
}

fn is_legacy_ott_slot(patch: &JishynPatch, bus_idx: usize, suffix: &str) -> bool {
    is_legacy_fx_slot_of_type(patch, bus_idx, suffix, "OTT", 1)
}

fn read_patch_norm_or(patch: &JishynPatch, id: &str, fallback: f32) -> f32 {
    patch
        .plain_params
        .get(id)
        .or_else(|| patch.params.get(id))
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0.0, 1.0))
        .unwrap_or(fallback)
}

// Resolve the stored mode through the same name, index and v1 normalization
// rules as patch application, independent of host parameter write order.
fn legacy_aux_is_mix(patch: &JishynPatch, idx: usize) -> bool {
    let mode = EnumParam::new("Filter Mode", FilterModeParam::Lp);
    let norm = resolve_patch_param_norm(patch, ["flt_mode_1", "flt_mode_2"][idx], mode.as_ptr());
    !jishyn_dsp::FilterMode::from(mode.preview_plain(norm)).uses_aux()
}

pub(super) fn migrate_mod_matrix_for_patch(patch: &JishynPatch) -> ModMatrixState {
    let mut mm = patch.mod_matrix;
    if patch.version < 12 {
        for idx in 0..2 {
            if legacy_aux_is_mix(patch, idx) {
                for slot in &mut mm.slots {
                    if slot.destination == ModDestination::filter_aux(idx) {
                        slot.destination = ModDestination::filter_mix(idx);
                    }
                }
            }
        }
    }
    if patch.version >= 9 {
        return mm;
    }
    if patch.version < 4 {
        for osc_idx in 0..4 {
            if legacy_osc_warp_state(patch, osc_idx + 1).swapped {
                let w1 = ModDestination::osc_warp(osc_idx);
                let w2 = ModDestination::osc_mod_depth(osc_idx);
                for slot in &mut mm.slots {
                    if slot.destination == w1 {
                        slot.destination = w2;
                    } else if slot.destination == w2 {
                        slot.destination = w1;
                    }
                }
            }
        }
    }
    for bus_idx in 0..jishyn_dsp::NUM_FX_BUSES {
        for slot_idx in 0..jishyn_dsp::NUM_FX_SLOTS {
            let suffix = (slot_idx + 1).to_string();
            if patch.version < 7 && is_legacy_chorus_slot(patch, bus_idx, &suffix) {
                let p_low_cut_old = ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 4);
                let p_high_cut_old = ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 5);
                let p_spread_old = ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 6);
                let p_fb_old = ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 7);
                let p_fb_new = ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 5);
                let p_low_cut_new = ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 6);
                let p_high_cut_new = ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 7);
                for slot in &mut mm.slots {
                    if slot.destination == p_low_cut_old {
                        slot.destination = p_low_cut_new;
                    } else if slot.destination == p_high_cut_old {
                        slot.destination = p_high_cut_new;
                    } else if slot.destination == p_spread_old {
                        *slot = jishyn_dsp::ModSlot::default();
                    } else if slot.destination == p_fb_old {
                        slot.destination = p_fb_new;
                    }
                }
            }
            if patch.version < 8 && is_legacy_phaser_slot(patch, bus_idx, &suffix) {
                let p_fb_old = ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 2);
                let p_fb_new = ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 4);
                for slot in &mut mm.slots {
                    if slot.destination == p_fb_old {
                        slot.destination = p_fb_new;
                    }
                }
            }
            if patch.version < 9 && is_legacy_reverb_slot(patch, bus_idx, &suffix) {
                let p_size_old = ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 0);
                let p_decay_old = ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 1);
                for slot in &mut mm.slots {
                    if slot.destination == p_size_old {
                        slot.destination = p_decay_old;
                    } else if slot.destination == p_decay_old {
                        slot.destination = p_size_old;
                    }
                }
            }
        }
    }
    mm
}

pub(super) fn resolve_patch_param_norm(patch: &JishynPatch, id: &str, ptr: ParamPtr) -> f32 {
    // SAFETY: Caller passes valid `ParamPtr` from a live `JishynPluginParams`.
    unsafe {
        if patch.version < 13 {
            let old_steps = if id.starts_with("ms_play_") {
                Some(2.0)
            } else if id.ends_with("_direct") {
                Some(3.0)
            } else {
                None
            };
            if (old_steps.is_some() || id.starts_with("ms_") || id == "noise_stereo")
                && !patch.plain_params.contains_key(id)
                && !patch.enum_names.contains_key(id)
            {
                if let Some(&norm) = patch.params.get(id) {
                    if let Some(steps) = old_steps {
                        if norm.is_finite() {
                            return ptr.preview_normalized((norm.clamp(0.0, 1.0) * steps).round());
                        }
                    }
                } else if id == "noise_stereo" {
                    return 0.5;
                } else if id.starts_with("ms_smooth_") {
                    return 0.05;
                } else if id.starts_with("ms_sync_") {
                    return ptr.preview_normalized(1.0);
                } else if id.starts_with("ms_play_") {
                    return 0.0;
                } else if id.starts_with("ms_sden_") {
                    return ptr.preview_normalized(7.0);
                }
            }
        }
        if patch.version < 4 {
            if let Some((prefix, osc_num)) = parse_osc_suffix(id) {
                let st = legacy_osc_warp_state(patch, osc_num);
                return match prefix {
                    "warp_mode_" => {
                        clamp_finite_norm(ptr.preview_normalized(st.warp1_mode_idx as f32), ptr)
                    }
                    "warp_amt_" => st.warp1_amt,
                    "warp2_mode_" => {
                        clamp_finite_norm(ptr.preview_normalized(st.warp2_mode_idx as f32), ptr)
                    }
                    "mod_depth_" => st.warp2_amt,
                    _ => ptr.default_normalized_value(),
                };
            }
        }
        match ptr {
            ParamPtr::EnumParam(_) => {
                let steps = ptr.step_count().unwrap_or(0);
                if let Some(raw_name) = patch.enum_names.get(id) {
                    let aliased = enum_name_alias(patch.version, id, raw_name);
                    if let Some(n) = ptr.string_to_normalized_value(aliased) {
                        return clamp_finite_norm(n, ptr);
                    }
                    if let Some(&plain) = patch.plain_params.get(id) {
                        if plain.is_finite() {
                            let idx = migrate_plain_enum_index(patch.version, id, plain);
                            if idx >= 0.0 && idx <= steps as f32 {
                                return clamp_finite_norm(ptr.preview_normalized(idx), ptr);
                            }
                        }
                    }
                    return ptr.default_normalized_value();
                }

                if let Some(&plain) = patch.plain_params.get(id) {
                    if plain.is_finite() && plain >= 0.0 {
                        let idx = migrate_plain_enum_index(patch.version, id, plain);
                        if idx <= steps as f32 {
                            return clamp_finite_norm(ptr.preview_normalized(idx), ptr);
                        }
                        return ptr.default_normalized_value();
                    }
                }

                if let Some(&raw_norm) = patch.params.get(id) {
                    if raw_norm.is_finite() {
                        let n = raw_norm.clamp(0.0, 1.0);
                        if patch.version < 3 && id.starts_with("wt_select_") {
                            let old_idx = (n * 4.0).round().clamp(0.0, 4.0);
                            return clamp_finite_norm(ptr.preview_normalized(old_idx + 1.0), ptr);
                        }
                        if (5..14).contains(&patch.version)
                            && (id.starts_with("warp_mode_") || id.starts_with("warp2_mode_"))
                        {
                            let old_idx = (n * 18.).round().clamp(0., 18.);
                            return clamp_finite_norm(ptr.preview_normalized(old_idx), ptr);
                        }
                        if patch.version < 5
                            && (id.starts_with("warp_mode_") || id.starts_with("warp2_mode_"))
                        {
                            let old_idx = (n * 11.0).round().clamp(0.0, 11.0);
                            return clamp_finite_norm(ptr.preview_normalized(old_idx), ptr);
                        }
                        if patch.version < 2 {
                            if let Some(migrated) =
                                migrate_legacy_v1_enum_norm(id, n, &patch.params, ptr)
                            {
                                return migrated;
                            }
                        }
                        // v15 appends Color, v17 Parametric EQ, v18 Comp and v19 MB Comp. Earlier name/plain entries were resolved above.
                        if (2..19).contains(&patch.version)
                            && super::parse_fx_type_param_coords(id).is_some()
                        {
                            return clamp_finite_norm(
                                ptr.preview_normalized((n * fx_type_steps(patch.version)).round()),
                                ptr,
                            );
                        }
                        if patch.version == 11
                            && (matches!(id, "flt_mode_1" | "flt_mode_2")
                                || id.contains("fx_flt_m_"))
                        {
                            let old_idx = (n * 17.).round();
                            return clamp_finite_norm(ptr.preview_normalized(old_idx), ptr);
                        }
                        return n;
                    }
                }

                if id.starts_with("fx_dist_m_") || id.starts_with("bus_b_fx_dist_m_") {
                    if let Some((type_id, dist_m_id, p1_id)) = legacy_distortion_slot_keys(id) {
                        if is_legacy_distortion_slot(patch, &type_id, &dist_m_id) {
                            let old_p1 = patch
                                .plain_params
                                .get(&p1_id)
                                .or_else(|| patch.params.get(&p1_id))
                                .copied()
                                .filter(|v| v.is_finite())
                                .unwrap_or(0.0)
                                .clamp(0.0, 1.0);
                            let idx =
                                jishyn_dsp::waveshaper::legacy_distortion_submode_index(old_p1);
                            return clamp_finite_norm(ptr.preview_normalized(idx as f32), ptr);
                        }
                    }
                }

                ptr.default_normalized_value()
            }
            ParamPtr::IntParam(_) => {
                if let Some(&plain) = patch.plain_params.get(id) {
                    if plain.is_finite() {
                        return clamp_finite_norm(ptr.preview_normalized(plain.round()), ptr);
                    }
                }
                if let Some(&norm) = patch.params.get(id) {
                    if norm.is_finite() {
                        let clamped = norm.clamp(0.0, 1.0);
                        if patch.version < 2 && id.starts_with("ms_steps_") {
                            let legacy_steps = (2.0 + clamped * 14.0).round();
                            return clamp_finite_norm(ptr.preview_normalized(legacy_steps), ptr);
                        }
                        return clamped;
                    }
                }
                ptr.default_normalized_value()
            }
            ParamPtr::FloatParam(_) => {
                // Generic rack parameters have no effect-specific default.
                if let Some((bus, "fx_p8_", suffix)) = parse_legacy_fx_param_key(id)
                    && !patch.plain_params.contains_key(id)
                    && !patch.params.contains_key(id)
                    && is_legacy_limiter_slot(patch, bus, suffix)
                {
                    return if patch.version < 16 { 1.0 } else { 0.0 };
                }
                if patch.version < 12 {
                    for (idx, (aux, mix)) in
                        [("flt_aux_1", "flt_mix_1"), ("flt_aux_2", "flt_mix_2")]
                            .into_iter()
                            .enumerate()
                    {
                        if id == aux || id == mix {
                            let old = read_patch_norm_or(patch, aux, 1.);
                            return match (legacy_aux_is_mix(patch, idx), id == mix) {
                                (true, true) | (false, false) => old,
                                (true, false) => 0.5,
                                (false, true) => 1.,
                            };
                        }
                    }
                }
                if patch.version < 10 {
                    if let Some((bus_idx, field, suffix)) = parse_legacy_fx_param_key(id) {
                        if is_legacy_ott_slot(patch, bus_idx, suffix) {
                            let pfx = fx_slot_prefix(bus_idx);
                            match field {
                                "fx_p2_" => {
                                    let old_norm = read_patch_norm_or(
                                        patch,
                                        &format!("{pfx}fx_p2_{suffix}"),
                                        0.50,
                                    );
                                    let old_scale = 0.25 * 16.0_f32.powf(old_norm);
                                    return jishyn_dsp::ott_time_scale_to_norm(old_scale);
                                }
                                "fx_p5_" | "fx_p6_" | "fx_p7_" | "fx_p8_" | "fx_p9_" => {
                                    return 0.50;
                                }
                                _ => {}
                            }
                        }
                    }
                }
                if patch.version < 9 {
                    if let Some((bus_idx, field, suffix)) = parse_legacy_fx_param_key(id) {
                        if is_legacy_reverb_slot(patch, bus_idx, suffix) {
                            let pfx = fx_slot_prefix(bus_idx);
                            match field {
                                "fx_p1_" => {
                                    let old_size = read_patch_norm_or(
                                        patch,
                                        &format!("{pfx}fx_p1_{suffix}"),
                                        0.55,
                                    );
                                    let old_decay = read_patch_norm_or(
                                        patch,
                                        &format!("{pfx}fx_p2_{suffix}"),
                                        0.60,
                                    );
                                    let g = (0.40 + 0.55 * old_decay).clamp(0.01, 0.999);
                                    let avg_delay_s =
                                        (1358.0 / 44_100.0) * (0.45 + old_size * 0.90);
                                    let rt60_s = -3.0 * avg_delay_s / g.log10();
                                    return jishyn_dsp::reverb_decay_secs_to_norm(rt60_s);
                                }
                                "fx_p2_" => {
                                    return read_patch_norm_or(
                                        patch,
                                        &format!("{pfx}fx_p1_{suffix}"),
                                        0.55,
                                    );
                                }
                                "fx_p9_" => return 0.65,
                                "fx_p10_" => return 0.25,
                                "fx_p11_" => return 0.15,
                                "fx_p12_" => return 0.72,
                                _ => {}
                            }
                        }
                    }
                }
                if patch.version < 8 {
                    if let Some((bus_idx, field, suffix)) = parse_legacy_fx_param_key(id) {
                        if is_legacy_phaser_slot(patch, bus_idx, suffix) {
                            let pfx = fx_slot_prefix(bus_idx);
                            match field {
                                "fx_p1_" => {
                                    let old_rate_n = read_patch_norm_or(
                                        patch,
                                        &format!("{pfx}fx_p1_{suffix}"),
                                        0.30,
                                    );
                                    let old_hz = 0.05 * 120.0_f32.powf(old_rate_n);
                                    return (old_hz / 10.0).clamp(0.0, 1.0).sqrt();
                                }
                                "fx_p3_" => return 0.50,
                                "fx_p5_" => {
                                    let old_fb = read_patch_norm_or(
                                        patch,
                                        &format!("{pfx}fx_p3_{suffix}"),
                                        0.50,
                                    );
                                    return (0.5 + old_fb * (0.88 / 0.95) * 0.5).clamp(0.0, 1.0);
                                }
                                "fx_p6_" => return 0.50,
                                "fx_p7_" => return 0.00,
                                "fx_p8_" => return 1.00,
                                _ => {}
                            }
                        }
                    }
                }
                if patch.version < 7 {
                    if let Some((bus_idx, field, suffix)) = parse_legacy_fx_param_key(id) {
                        if is_legacy_chorus_slot(patch, bus_idx, suffix) {
                            let pfx = fx_slot_prefix(bus_idx);
                            match field {
                                "fx_p1_" => {
                                    let old_rate_n = read_patch_norm_or(
                                        patch,
                                        &format!("{pfx}fx_p1_{suffix}"),
                                        0.35,
                                    );
                                    let old_hz = 0.05 * 100.0_f32.powf(old_rate_n);
                                    return (old_hz / 10.0).clamp(0.0, 1.0).sqrt();
                                }
                                "fx_p3_" => {
                                    let old_dim = read_patch_norm_or(
                                        patch,
                                        &format!("{pfx}fx_p3_{suffix}"),
                                        0.75,
                                    );
                                    return jishyn_dsp::chorus_delay_ms_to_norm(
                                        6.5 + old_dim * 6.5,
                                    );
                                }
                                "fx_p5_" => {
                                    let old_dim = read_patch_norm_or(
                                        patch,
                                        &format!("{pfx}fx_p3_{suffix}"),
                                        0.75,
                                    );
                                    return jishyn_dsp::chorus_delay_ms_to_norm(
                                        6.5 + old_dim * 7.7,
                                    );
                                }
                                "fx_p6_" => {
                                    let old_fb = read_patch_norm_or(
                                        patch,
                                        &format!("{pfx}fx_p8_{suffix}"),
                                        0.0,
                                    );
                                    return (old_fb * (0.75 / 0.95)).clamp(0.0, 1.0);
                                }
                                "fx_p7_" => {
                                    return read_patch_norm_or(
                                        patch,
                                        &format!("{pfx}fx_p5_{suffix}"),
                                        0.0,
                                    );
                                }
                                "fx_p8_" => {
                                    return read_patch_norm_or(
                                        patch,
                                        &format!("{pfx}fx_p6_{suffix}"),
                                        1.0,
                                    );
                                }
                                _ => {}
                            }
                        }
                    }
                }
                if (id.starts_with("fx_p1_") || id.starts_with("bus_b_fx_p1_"))
                    && !patch.enum_names.contains_key("fx_dist_m_1")
                    && (patch.params.contains_key(id) || patch.plain_params.contains_key(id))
                {
                    if let Some((type_id, dist_m_id, _)) = legacy_distortion_slot_keys(id) {
                        if is_legacy_distortion_slot(patch, &type_id, &dist_m_id) {
                            return 0.50;
                        }
                    }
                }
                if let Some(&plain) = patch.plain_params.get(id) {
                    if plain.is_finite() {
                        return clamp_finite_norm(ptr.preview_normalized(plain), ptr);
                    }
                }
                if let Some(&norm) = patch.params.get(id) {
                    if norm.is_finite() {
                        return norm.clamp(0.0, 1.0);
                    }
                }
                ptr.default_normalized_value()
            }
            ParamPtr::BoolParam(_) => {
                if let Some(&plain) = patch.plain_params.get(id) {
                    if plain.is_finite() {
                        return if plain >= 0.5 { 1.0 } else { 0.0 };
                    }
                }
                if let Some(&norm) = patch.params.get(id) {
                    if norm.is_finite() {
                        return if norm >= 0.5 { 1.0 } else { 0.0 };
                    }
                }
                if let Some(suffix) = id.strip_prefix("ins_enabled_") {
                    let mode_id = format!("ins_mode_{suffix}");
                    if let Some(name) = patch.enum_names.get(&mode_id) {
                        if !name.eq_ignore_ascii_case("Off") {
                            return 1.0;
                        }
                    } else if let Some(&plain) = patch.plain_params.get(&mode_id) {
                        if plain.is_finite() && plain >= 0.5 {
                            return 1.0;
                        }
                    } else if let Some(&norm) = patch.params.get(&mode_id) {
                        if norm.is_finite() && norm > 1e-4 {
                            return 1.0;
                        }
                    }
                }
                if patch.version < 6 {
                    if id == "dc_blocker" {
                        return 1.0;
                    }
                    if id.starts_with("fx_lim_dc_")
                        || id.starts_with("bus_b_fx_lim_dc_")
                        || id.starts_with("bus_c_fx_lim_dc_")
                        || id.starts_with("fx_clip_dc_")
                        || id.starts_with("bus_b_fx_clip_dc_")
                        || id.starts_with("bus_c_fx_clip_dc_")
                    {
                        return 0.0;
                    }
                }
                ptr.default_normalized_value()
            }
        }
    }
}
