//! Modular FX Unit operations: add, insert, replace, remove, intra-lane reorder
//! (`FxRackOrder` splice), cross-lane move, Alt+Drag duplicate (with `ModMatrix` cloning),
//! reset, and lane bulk actions.

use super::{FxRackHost, FxRackParams};
use crate::fx_units::params::{
    CurveDynamicsModeParam, CurvePolarityModeParam, DetectorFilterModeParam, MbBandCountParam,
};
use crate::fx_units::{ColorMidiModeParam, ColorModeParam, ColorResParam, ColorRootKeyParam};
use std::sync::Arc;

use jishyn_dsp::mod_matrix::{ModDestination, ModMatrixSource, ModSlot};
use jishyn_dsp::{FxType, MB_BAND_LEVEL_DEFAULT_NORM, NUM_FX_BUSES, NUM_FX_SLOTS};
use nih_plug::prelude::{GuiContext, ParamSetter};

use super::params::{
    DiopserStagesParam, DistortionModeParam, FilterModeParam, FxBusTopologyParam,
    FxFilterSlopeParam, FxSlotPluginParams, FxTypeParam, PhaserPolesParam,
};

pub(crate) struct FxPickerCategory {
    pub title: &'static str,
    pub items: &'static [(&'static str, FxTypeParam)],
}

pub(crate) const FX_PICKER_LEFT_COL: &[FxPickerCategory] = &[
    FxPickerCategory {
        title: "DYNAMICS",
        items: &[
            ("OTT", FxTypeParam::Ott),
            ("Limiter", FxTypeParam::Limiter),
            ("Comp", FxTypeParam::Comp),
            ("MB Comp", FxTypeParam::MultibandComp),
        ],
    },
    FxPickerCategory {
        title: "DISTORTION",
        items: &[
            ("Distortion", FxTypeParam::Distortion),
            ("MB Dist", FxTypeParam::MultibandDist),
        ],
    },
    FxPickerCategory {
        title: "UTILITY",
        items: &[
            ("Utility", FxTypeParam::Utility),
            ("Clipper", FxTypeParam::JSatClipper),
        ],
    },
    FxPickerCategory {
        title: "FILTER / EQ",
        items: &[("Parametric EQ", FxTypeParam::ParametricEq)],
    },
    FxPickerCategory {
        title: "SPECTRAL",
        items: &[("Color", FxTypeParam::Color)],
    },
];

pub(crate) const FX_PICKER_RIGHT_COL: &[FxPickerCategory] = &[
    FxPickerCategory {
        title: "MODULATION",
        items: &[
            ("Chorus", FxTypeParam::Chorus),
            ("Flanger", FxTypeParam::Flanger),
            ("Phaser", FxTypeParam::Phaser),
            ("Freq Shift", FxTypeParam::FreqShifter),
        ],
    },
    FxPickerCategory {
        title: "TIME & SPACE",
        items: &[
            ("Delay", FxTypeParam::Delay),
            ("Reverb", FxTypeParam::Reverb),
            ("Convolution", FxTypeParam::Convolution),
        ],
    },
    FxPickerCategory {
        title: "FILTER & TONE",
        items: &[
            ("Filter", FxTypeParam::Filter),
            ("Talk-Wah", FxTypeParam::TalkWah),
            ("Dispersion", FxTypeParam::Diopser),
            ("Tube Res.", FxTypeParam::TubeResonator),
        ],
    },
];

#[inline]
pub(crate) fn slot_enabled_for_bus<P: FxRackParams>(
    p: &Arc<P>,
    bus_idx: usize,
    slot_idx: usize,
) -> bool {
    p.fx_bus_slots(bus_idx)[slot_idx].enabled.value()
}

struct SlotSnapshot {
    en: bool,
    ty: FxTypeParam,
    stk: i32,
    p_main: [f32; 4],
    p_eq: [f32; 4],
    p_extra: [f32; 4],
    rev_frz: bool,
    flt_m: FilterModeParam,
    flt_s: FxFilterSlopeParam,
    diop_s: DiopserStagesParam,
    ph_poles: PhaserPolesParam,
    ph_inv: bool,
    tr_flt: bool,
    tr_dirty: bool,
    util_inv_l: bool,
    util_inv_r: bool,
    lim_tp: bool,
    lim_dc: bool,
    clip_pcm: bool,
    clip_dc: bool,
    dist_m: DistortionModeParam,
    ch_sync: bool,
    fs_kt: bool,
    p13: f32,
    mbc_n: MbBandCountParam,
    comp_mode: CurveDynamicsModeParam,
    comp_polarity: CurvePolarityModeParam,
    comp_dc_block: bool,
    comp_sc_filter: DetectorFilterModeParam,
    color_mode: ColorModeParam,
    color_res: ColorResParam,
    color_midi: ColorMidiModeParam,
    color_key: ColorRootKeyParam,
    color_gate_mute: bool,
    color_formant_snap: bool,
    color_active_mask: i32,
    color_suppress_mask: i32,
    talk_wah_bright: bool,
    fs_bands: [bool; 3],
    conv_rev: bool,
    conv_norm: bool,
    mb_bands: [(DistortionModeParam, bool, bool, f32, f32, f32, f32); 3],
}

fn capture_slot(s: &FxSlotPluginParams) -> SlotSnapshot {
    SlotSnapshot {
        en: s.enabled.value(),
        ty: s.fx_type.value(),
        stk: s.stack.value(),
        p_main: [s.p1.value(), s.p2.value(), s.p3.value(), s.p4.value()],
        p_eq: [s.p5.value(), s.p6.value(), s.p7.value(), s.p8.value()],
        p_extra: [s.p9.value(), s.p10.value(), s.p11.value(), s.p12.value()],
        rev_frz: s.reverb_freeze.value(),
        flt_m: s.filter_mode.value(),
        flt_s: s.filter_slope.value(),
        diop_s: s.diopser_stages.value(),
        ph_poles: s.phaser_poles.value(),
        ph_inv: s.phaser_invert.value(),
        tr_flt: s.tube_res_filter_enabled.value(),
        tr_dirty: s.tube_res_dirty_lfo.value(),
        util_inv_l: s.utility_inv_l.value(),
        util_inv_r: s.utility_inv_r.value(),
        lim_tp: s.limiter_true_peak.value(),
        lim_dc: s.limiter_dc_block.value(),
        clip_pcm: s.clipper_pcm.value(),
        clip_dc: s.clipper_dc_block.value(),
        dist_m: s.distortion_mode.value(),
        ch_sync: s.chorus_sync.value(),
        p13: s.p13.value(),
        mbc_n: s.mbc_n.value(),
        comp_mode: s.comp_mode.value(),
        comp_polarity: s.comp_polarity.value(),
        comp_dc_block: s.comp_dc_block.value(),
        comp_sc_filter: s.comp_sc_filter.value(),
        color_mode: s.color_mode.value(),
        color_res: s.color_res.value(),
        color_midi: s.color_midi.value(),
        color_key: s.color_key.value(),
        color_gate_mute: s.color_gate_mute.value(),
        color_formant_snap: s.color_formant_snap.value(),
        color_active_mask: s.color_active_mask.value(),
        color_suppress_mask: s.color_suppress_mask.value(),
        talk_wah_bright: s.talk_wah_bright.value(),
        fs_kt: s.freq_shift_keytrack.value(),
        fs_bands: [
            s.freq_shift_low.value(),
            s.freq_shift_mid.value(),
            s.freq_shift_high.value(),
        ],
        conv_rev: s.conv_reverse.value(),
        conv_norm: s.conv_normalize.value(),
        mb_bands: std::array::from_fn(|b| {
            let mb = &s.mb_bands[b];
            (
                mb.mode.value(),
                mb.enabled.value(),
                mb.solo.value(),
                mb.drive.value(),
                mb.bias.value(),
                mb.level.value(),
                mb.mix.value(),
            )
        }),
    }
}

fn write_param<T: nih_plug::prelude::Param>(setter: &ParamSetter, p: &T, v: T::Plain) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}
fn write_slot(setter: &ParamSetter, s: &FxSlotPluginParams, snap: SlotSnapshot) {
    setter.begin_set_parameter(&s.enabled);
    setter.set_parameter(&s.enabled, snap.en);
    setter.end_set_parameter(&s.enabled);

    setter.begin_set_parameter(&s.fx_type);
    setter.set_parameter(&s.fx_type, snap.ty);
    setter.end_set_parameter(&s.fx_type);

    setter.begin_set_parameter(&s.stack);
    setter.set_parameter(&s.stack, snap.stk);
    setter.end_set_parameter(&s.stack);

    for (k, param) in s.params_array().into_iter().enumerate() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, snap.p_main[k]);
        setter.end_set_parameter(param);
    }
    for (k, param) in s.eq_params_array().into_iter().enumerate() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, snap.p_eq[k]);
        setter.end_set_parameter(param);
    }
    for (k, param) in s.extra_params_array().into_iter().enumerate() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, snap.p_extra[k]);
        setter.end_set_parameter(param);
    }
    setter.begin_set_parameter(&s.reverb_freeze);
    setter.set_parameter(&s.reverb_freeze, snap.rev_frz);
    setter.end_set_parameter(&s.reverb_freeze);

    setter.begin_set_parameter(&s.filter_mode);
    setter.set_parameter(&s.filter_mode, snap.flt_m);
    setter.end_set_parameter(&s.filter_mode);

    setter.begin_set_parameter(&s.filter_slope);
    setter.set_parameter(&s.filter_slope, snap.flt_s);
    setter.end_set_parameter(&s.filter_slope);

    setter.begin_set_parameter(&s.diopser_stages);
    setter.set_parameter(&s.diopser_stages, snap.diop_s);
    setter.end_set_parameter(&s.diopser_stages);

    setter.begin_set_parameter(&s.phaser_poles);
    setter.set_parameter(&s.phaser_poles, snap.ph_poles);
    setter.end_set_parameter(&s.phaser_poles);
    setter.begin_set_parameter(&s.phaser_invert);
    setter.set_parameter(&s.phaser_invert, snap.ph_inv);
    setter.end_set_parameter(&s.phaser_invert);

    setter.begin_set_parameter(&s.tube_res_filter_enabled);
    setter.set_parameter(&s.tube_res_filter_enabled, snap.tr_flt);
    setter.end_set_parameter(&s.tube_res_filter_enabled);

    setter.begin_set_parameter(&s.tube_res_dirty_lfo);
    setter.set_parameter(&s.tube_res_dirty_lfo, snap.tr_dirty);
    setter.end_set_parameter(&s.tube_res_dirty_lfo);

    setter.begin_set_parameter(&s.utility_inv_l);
    setter.set_parameter(&s.utility_inv_l, snap.util_inv_l);
    setter.end_set_parameter(&s.utility_inv_l);

    setter.begin_set_parameter(&s.utility_inv_r);
    setter.set_parameter(&s.utility_inv_r, snap.util_inv_r);
    setter.end_set_parameter(&s.utility_inv_r);

    setter.begin_set_parameter(&s.limiter_true_peak);
    setter.set_parameter(&s.limiter_true_peak, snap.lim_tp);
    setter.end_set_parameter(&s.limiter_true_peak);

    setter.begin_set_parameter(&s.limiter_dc_block);
    setter.set_parameter(&s.limiter_dc_block, snap.lim_dc);
    setter.end_set_parameter(&s.limiter_dc_block);

    setter.begin_set_parameter(&s.clipper_pcm);
    setter.set_parameter(&s.clipper_pcm, snap.clip_pcm);
    setter.end_set_parameter(&s.clipper_pcm);

    setter.begin_set_parameter(&s.clipper_dc_block);
    setter.set_parameter(&s.clipper_dc_block, snap.clip_dc);
    setter.end_set_parameter(&s.clipper_dc_block);

    setter.begin_set_parameter(&s.distortion_mode);
    setter.set_parameter(&s.distortion_mode, snap.dist_m);
    setter.end_set_parameter(&s.distortion_mode);

    setter.begin_set_parameter(&s.chorus_sync);
    setter.set_parameter(&s.chorus_sync, snap.ch_sync);
    setter.end_set_parameter(&s.chorus_sync);

    setter.begin_set_parameter(&s.freq_shift_keytrack);
    setter.set_parameter(&s.freq_shift_keytrack, snap.fs_kt);
    setter.end_set_parameter(&s.freq_shift_keytrack);
    write_param(setter, &s.p13, snap.p13);
    write_param(setter, &s.mbc_n, snap.mbc_n);
    write_param(setter, &s.comp_mode, snap.comp_mode);
    write_param(setter, &s.comp_polarity, snap.comp_polarity);
    write_param(setter, &s.comp_dc_block, snap.comp_dc_block);
    write_param(setter, &s.comp_sc_filter, snap.comp_sc_filter);
    write_param(setter, &s.color_mode, snap.color_mode);
    write_param(setter, &s.color_res, snap.color_res);
    write_param(setter, &s.color_midi, snap.color_midi);
    write_param(setter, &s.color_key, snap.color_key);
    write_param(setter, &s.color_gate_mute, snap.color_gate_mute);
    write_param(setter, &s.color_formant_snap, snap.color_formant_snap);
    write_param(setter, &s.color_active_mask, snap.color_active_mask);
    write_param(setter, &s.color_suppress_mask, snap.color_suppress_mask);
    setter.begin_set_parameter(&s.talk_wah_bright);
    setter.set_parameter(&s.talk_wah_bright, snap.talk_wah_bright);
    setter.end_set_parameter(&s.talk_wah_bright);

    for (p, v) in [
        (&s.freq_shift_low, snap.fs_bands[0]),
        (&s.freq_shift_mid, snap.fs_bands[1]),
        (&s.freq_shift_high, snap.fs_bands[2]),
        (&s.conv_reverse, snap.conv_rev),
        (&s.conv_normalize, snap.conv_norm),
    ] {
        setter.begin_set_parameter(p);
        setter.set_parameter(p, v);
        setter.end_set_parameter(p);
    }

    for (b, (m, en, solo, drv, bias, lvl, mix)) in snap.mb_bands.into_iter().enumerate() {
        let mb = &s.mb_bands[b];
        setter.begin_set_parameter(&mb.mode);
        setter.set_parameter(&mb.mode, m);
        setter.end_set_parameter(&mb.mode);
        setter.begin_set_parameter(&mb.enabled);
        setter.set_parameter(&mb.enabled, en);
        setter.end_set_parameter(&mb.enabled);
        setter.begin_set_parameter(&mb.solo);
        setter.set_parameter(&mb.solo, solo);
        setter.end_set_parameter(&mb.solo);
        for (fp, val) in [
            (&mb.drive, drv),
            (&mb.bias, bias),
            (&mb.level, lvl),
            (&mb.mix, mix),
        ] {
            setter.begin_set_parameter(fp);
            setter.set_parameter(fp, val);
            setter.end_set_parameter(fp);
        }
    }
}

fn write_slot_defaults_for_type(
    setter: &ParamSetter,
    slot: &FxSlotPluginParams,
    val: FxTypeParam,
    reset_stack_and_enable: bool,
) {
    let ty: FxType = val.into();
    if reset_stack_and_enable {
        setter.begin_set_parameter(&slot.enabled);
        setter.set_parameter(&slot.enabled, true);
        setter.end_set_parameter(&slot.enabled);

        setter.begin_set_parameter(&slot.stack);
        setter.set_parameter(&slot.stack, 1);
        setter.end_set_parameter(&slot.stack);
    }

    setter.begin_set_parameter(&slot.fx_type);
    setter.set_parameter(&slot.fx_type, val);
    setter.end_set_parameter(&slot.fx_type);

    let defs = jishyn_dsp::FxSlotParams::default_params_for_type(ty);
    for (p, def_v) in slot.params_array().into_iter().zip(defs) {
        setter.begin_set_parameter(p);
        setter.set_parameter(p, def_v);
        setter.end_set_parameter(p);
    }
    let eq_defs = jishyn_dsp::FxSlotParams::default_eq_params_for_type(ty);
    for (p, def_v) in slot.eq_params_array().into_iter().zip(eq_defs) {
        setter.begin_set_parameter(p);
        setter.set_parameter(p, def_v);
        setter.end_set_parameter(p);
    }
    let extra_defs = jishyn_dsp::FxSlotParams::default_extra_params_for_type(ty);
    for (p, def_v) in slot.extra_params_array().into_iter().zip(extra_defs) {
        setter.begin_set_parameter(p);
        setter.set_parameter(p, def_v);
        setter.end_set_parameter(p);
    }
    setter.begin_set_parameter(&slot.reverb_freeze);
    setter.set_parameter(&slot.reverb_freeze, false);
    setter.end_set_parameter(&slot.reverb_freeze);
    setter.begin_set_parameter(&slot.filter_mode);
    setter.set_parameter(&slot.filter_mode, FilterModeParam::Lp);
    setter.end_set_parameter(&slot.filter_mode);
    setter.begin_set_parameter(&slot.filter_slope);
    setter.set_parameter(&slot.filter_slope, FxFilterSlopeParam::Db12);
    setter.end_set_parameter(&slot.filter_slope);
    setter.begin_set_parameter(&slot.diopser_stages);
    setter.set_parameter(&slot.diopser_stages, DiopserStagesParam::S32);
    setter.end_set_parameter(&slot.diopser_stages);
    setter.begin_set_parameter(&slot.phaser_poles);
    setter.set_parameter(&slot.phaser_poles, PhaserPolesParam::P6);
    setter.end_set_parameter(&slot.phaser_poles);
    setter.begin_set_parameter(&slot.phaser_invert);
    setter.set_parameter(&slot.phaser_invert, false);
    setter.end_set_parameter(&slot.phaser_invert);
    setter.begin_set_parameter(&slot.distortion_mode);
    setter.set_parameter(&slot.distortion_mode, DistortionModeParam::ClassicA);
    setter.end_set_parameter(&slot.distortion_mode);
    setter.begin_set_parameter(&slot.chorus_sync);
    setter.set_parameter(&slot.chorus_sync, false);
    setter.end_set_parameter(&slot.chorus_sync);
    setter.begin_set_parameter(&slot.freq_shift_keytrack);
    setter.set_parameter(&slot.freq_shift_keytrack, false);
    setter.end_set_parameter(&slot.freq_shift_keytrack);
    write_param(setter, &slot.p13, 0.5);
    write_param(setter, &slot.mbc_n, MbBandCountParam::Three);
    write_param(setter, &slot.comp_mode, CurveDynamicsModeParam::Comp);
    write_param(setter, &slot.comp_polarity, CurvePolarityModeParam::Sym);
    write_param(setter, &slot.comp_dc_block, true);
    write_param(setter, &slot.comp_sc_filter, DetectorFilterModeParam::Off);
    write_param(setter, &slot.color_mode, ColorModeParam::Remap);
    write_param(setter, &slot.color_res, ColorResParam::High);
    write_param(setter, &slot.color_midi, ColorMidiModeParam::Off);
    write_param(setter, &slot.color_key, ColorRootKeyParam::C);
    write_param(setter, &slot.color_gate_mute, true);
    write_param(setter, &slot.color_formant_snap, false);
    write_param(setter, &slot.color_active_mask, 1453);
    write_param(setter, &slot.color_suppress_mask, 0);
    setter.begin_set_parameter(&slot.talk_wah_bright);
    setter.set_parameter(&slot.talk_wah_bright, false);
    setter.end_set_parameter(&slot.talk_wah_bright);
    for p in [
        &slot.freq_shift_low,
        &slot.freq_shift_mid,
        &slot.freq_shift_high,
    ] {
        setter.begin_set_parameter(p);
        setter.set_parameter(p, true);
        setter.end_set_parameter(p);
    }
    setter.begin_set_parameter(&slot.tube_res_filter_enabled);
    setter.set_parameter(&slot.tube_res_filter_enabled, true);
    setter.end_set_parameter(&slot.tube_res_filter_enabled);
    setter.begin_set_parameter(&slot.tube_res_dirty_lfo);
    setter.set_parameter(&slot.tube_res_dirty_lfo, true);
    setter.end_set_parameter(&slot.tube_res_dirty_lfo);
    setter.begin_set_parameter(&slot.utility_inv_l);
    setter.set_parameter(&slot.utility_inv_l, false);
    setter.end_set_parameter(&slot.utility_inv_l);
    setter.begin_set_parameter(&slot.utility_inv_r);
    setter.set_parameter(&slot.utility_inv_r, false);
    setter.end_set_parameter(&slot.utility_inv_r);
    setter.begin_set_parameter(&slot.limiter_true_peak);
    setter.set_parameter(&slot.limiter_true_peak, false);
    setter.end_set_parameter(&slot.limiter_true_peak);
    setter.begin_set_parameter(&slot.limiter_dc_block);
    setter.set_parameter(&slot.limiter_dc_block, true);
    setter.end_set_parameter(&slot.limiter_dc_block);
    setter.begin_set_parameter(&slot.clipper_pcm);
    setter.set_parameter(&slot.clipper_pcm, true);
    setter.end_set_parameter(&slot.clipper_pcm);
    setter.begin_set_parameter(&slot.clipper_dc_block);
    setter.set_parameter(&slot.clipper_dc_block, true);
    setter.end_set_parameter(&slot.clipper_dc_block);
    setter.begin_set_parameter(&slot.conv_reverse);
    setter.set_parameter(&slot.conv_reverse, false);
    setter.end_set_parameter(&slot.conv_reverse);
    setter.begin_set_parameter(&slot.conv_normalize);
    setter.set_parameter(&slot.conv_normalize, true);
    setter.end_set_parameter(&slot.conv_normalize);
    for mb in &slot.mb_bands {
        setter.begin_set_parameter(&mb.mode);
        setter.set_parameter(&mb.mode, DistortionModeParam::ClassicA);
        setter.end_set_parameter(&mb.mode);
        setter.begin_set_parameter(&mb.enabled);
        setter.set_parameter(&mb.enabled, true);
        setter.end_set_parameter(&mb.enabled);
        setter.begin_set_parameter(&mb.solo);
        setter.set_parameter(&mb.solo, false);
        setter.end_set_parameter(&mb.solo);
        for (fp, val) in [
            (&mb.drive, 0.30),
            (&mb.bias, 0.50),
            (&mb.level, MB_BAND_LEVEL_DEFAULT_NORM),
            (&mb.mix, 1.00),
        ] {
            setter.begin_set_parameter(fp);
            setter.set_parameter(fp, val);
            setter.end_set_parameter(fp);
        }
    }
}

fn clear_mod_routes_for_slot<P: FxRackParams>(params: &Arc<P>, bus: usize, slot: usize) {
    let Some(mut mat) = params.matrix() else {
        return;
    };
    let mut changed = false;
    for s in &mut mat.slots {
        if let Some((b, sl, _)) = s.destination.fx_slot_param_coords() {
            if b == bus && sl == slot {
                *s = ModSlot::default();
                changed = true;
            }
        }
    }
    if changed {
        mat.rebuild_index();
        params.store_matrix(mat);
    }
}

fn remap_mod_routes<P: FxRackParams>(
    params: &Arc<P>,
    from_bus: usize,
    from_slot: usize,
    to_bus: usize,
    to_slot: usize,
) {
    let Some(mut mat) = params.matrix() else {
        return;
    };
    let mut changed = false;
    for s in &mut mat.slots {
        if let Some((b, sl, p)) = s.destination.fx_slot_param_coords() {
            if b == from_bus && sl == from_slot {
                s.destination = ModDestination::fx_bus_slot_param(to_bus, to_slot, p);
                changed = true;
            }
        }
    }
    if changed {
        mat.rebuild_index();
        params.store_matrix(mat);
    }
}

fn clone_mod_routes<P: FxRackParams>(
    params: &Arc<P>,
    from_bus: usize,
    from_slot: usize,
    to_bus: usize,
    to_slot: usize,
) {
    let Some(mut mat) = params.matrix() else {
        return;
    };
    let to_clone: Vec<(ModSlot, usize)> = mat
        .slots
        .iter()
        .filter_map(|s| {
            if !s.enabled || s.source == ModMatrixSource::None {
                return None;
            }
            let (b, sl, p) = s.destination.fx_slot_param_coords()?;
            if b == from_bus && sl == from_slot {
                Some((*s, p))
            } else {
                None
            }
        })
        .collect();
    if to_clone.is_empty() {
        return;
    }
    let mut changed = false;
    for (src_slot, p) in to_clone {
        if let Some(empty) = mat
            .slots
            .iter_mut()
            .find(|s| !s.enabled || s.source == ModMatrixSource::None)
        {
            let mut cloned = src_slot;
            cloned.destination = ModDestination::fx_bus_slot_param(to_bus, to_slot, p);
            *empty = cloned;
            changed = true;
        } else {
            break;
        }
    }
    if changed {
        mat.rebuild_index();
        params.store_matrix(mat);
    }
}

/// Adds a new FX unit of type `val` into `bus` at visual insertion index `insert_pos`.
pub(crate) fn add_fx_at<P: FxRackParams>(
    params: &Arc<P>,
    gui_context: &dyn GuiContext,
    mod_ui: &Arc<dyn FxRackHost<Params = P>>,
    bus: usize,
    insert_pos: usize,
    val: FxTypeParam,
) -> Option<usize> {
    if bus >= NUM_FX_BUSES || val == FxTypeParam::Off {
        return None;
    }
    let mut order = params.reconciled_fx_rack_order();
    let slot_idx = order.first_free_slot(bus)?;
    let setter = ParamSetter::new(gui_context);
    params.reset_fx_curve(bus, slot_idx, val);
    params.store_fx_eq_slot(bus, slot_idx, Default::default());
    write_slot_defaults_for_type(&setter, &params.fx_bus_slots(bus)[slot_idx], val, true);
    clear_mod_routes_for_slot(params, bus, slot_idx);
    if let Ok(mut guard) = params.fx_conv_ir_paths().lock() {
        guard.remove(&super::params::conv_slot_key(bus, slot_idx));
    }
    mod_ui
        .conv_bank()
        .set_slot_impulse(bus * NUM_FX_SLOTS + slot_idx, None);
    mod_ui.set_fx_eq_subtab(bus, slot_idx, false);
    mod_ui.set_fx_mb_tab(bus, slot_idx, 0);
    mod_ui.set_fx_collapsed(bus, slot_idx, false);
    order.insert_at(bus, insert_pos, slot_idx);
    params.store_order(order);
    mod_ui
        .fx_swap_queue()
        .provision_slot(bus, slot_idx, FxType::from(val), 1);
    if val == FxTypeParam::Convolution {
        mod_ui.conv_bank().request_sync();
    }
    Some(slot_idx)
}

/// Replaces the effect in `(bus, slot)` while keeping its exact visual position in the lane.
pub(crate) fn replace_fx_slot<P: FxRackParams>(
    params: &Arc<P>,
    gui_context: &dyn GuiContext,
    mod_ui: &Arc<dyn FxRackHost<Params = P>>,
    bus: usize,
    slot: usize,
    val: FxTypeParam,
) {
    if bus >= NUM_FX_BUSES || slot >= NUM_FX_SLOTS || val == FxTypeParam::Off {
        return;
    }
    let setter = ParamSetter::new(gui_context);
    let slot_params = &params.fx_bus_slots(bus)[slot];
    params.reset_fx_curve(bus, slot, val);
    params.store_fx_eq_slot(bus, slot, Default::default());
    write_slot_defaults_for_type(&setter, slot_params, val, true);
    clear_mod_routes_for_slot(params, bus, slot);
    if let Ok(mut guard) = params.fx_conv_ir_paths().lock() {
        guard.remove(&super::params::conv_slot_key(bus, slot));
    }
    mod_ui
        .conv_bank()
        .set_slot_impulse(bus * NUM_FX_SLOTS + slot, None);
    mod_ui.set_fx_eq_subtab(bus, slot, false);
    mod_ui.set_fx_mb_tab(bus, slot, 0);
    mod_ui.set_fx_collapsed(bus, slot, false);
    mod_ui
        .fx_swap_queue()
        .provision_slot(bus, slot, FxType::from(val), 1);
    if val == FxTypeParam::Convolution {
        mod_ui.conv_bank().request_sync();
    }
}

/// Resets an existing FX unit's parameters back to defaults for its current `FxType`.
pub(crate) fn reset_fx_slot_defaults<P: FxRackParams>(
    params: &Arc<P>,
    gui_context: &dyn GuiContext,
    mod_ui: &Arc<dyn FxRackHost<Params = P>>,
    bus: usize,
    slot: usize,
) {
    if bus >= NUM_FX_BUSES || slot >= NUM_FX_SLOTS {
        return;
    }
    let slot_params = &params.fx_bus_slots(bus)[slot];
    let cur = slot_params.fx_type.value();
    if cur == FxTypeParam::Off {
        return;
    }
    let setter = ParamSetter::new(gui_context);
    params.reset_fx_curve(bus, slot, cur);
    params.store_fx_eq_slot(bus, slot, Default::default());
    write_slot_defaults_for_type(&setter, slot_params, cur, false);
    mod_ui.set_fx_eq_subtab(bus, slot, false);
    mod_ui.set_fx_mb_tab(bus, slot, 0);
}

/// Removes an FX unit from `bus`, freeing its backing slot, clearing its mod routes, and retiring its engine.
pub(crate) fn remove_fx_slot<P: FxRackParams>(
    params: &Arc<P>,
    gui_context: &dyn GuiContext,
    mod_ui: &Arc<dyn FxRackHost<Params = P>>,
    bus: usize,
    slot: usize,
) {
    if bus >= NUM_FX_BUSES || slot >= NUM_FX_SLOTS {
        return;
    }
    let mut order = params.reconciled_fx_rack_order();
    order.remove_slot(bus, slot);
    params.store_order(order);

    let setter = ParamSetter::new(gui_context);
    params.reset_fx_curve(bus, slot, FxTypeParam::Off);
    params.store_fx_eq_slot(bus, slot, Default::default());
    write_slot_defaults_for_type(
        &setter,
        &params.fx_bus_slots(bus)[slot],
        FxTypeParam::Off,
        true,
    );
    clear_mod_routes_for_slot(params, bus, slot);
    if let Ok(mut guard) = params.fx_conv_ir_paths().lock() {
        guard.remove(&super::params::conv_slot_key(bus, slot));
    }
    mod_ui
        .conv_bank()
        .set_slot_impulse(bus * NUM_FX_SLOTS + slot, None);
    mod_ui.set_fx_eq_subtab(bus, slot, false);
    mod_ui.set_fx_mb_tab(bus, slot, 0);
    mod_ui.set_fx_collapsed(bus, slot, false);
    mod_ui
        .fx_swap_queue()
        .provision_slot(bus, slot, FxType::Off, 0);
}

/// Reorders a card within the same lane by mutating ONLY `FxRackOrder` (zero param copies,
/// zero ModMatrix remapping, DAW automation preserved!).
pub(crate) fn reorder_fx_within_lane<P: FxRackParams>(
    params: &Arc<P>,
    bus: usize,
    from_pos: usize,
    to_pos: usize,
) -> bool {
    let mut order = params.reconciled_fx_rack_order();
    if order.move_within_lane(bus, from_pos, to_pos) {
        params.store_order(order);
        true
    } else {
        false
    }
}

/// Moves an FX unit from `(from_bus, from_slot)` to `(to_bus, to_pos)`, copying all parameters,
/// `STK`, UI state, and remapping `ModMatrix` routes.
pub(crate) fn move_fx_across_lanes<P: FxRackParams>(
    params: &Arc<P>,
    gui_context: &dyn GuiContext,
    mod_ui: &Arc<dyn FxRackHost<Params = P>>,
    from_bus: usize,
    from_slot: usize,
    to_bus: usize,
    to_pos: usize,
) -> Option<usize> {
    if from_bus == to_bus
        || from_bus >= NUM_FX_BUSES
        || to_bus >= NUM_FX_BUSES
        || from_slot >= NUM_FX_SLOTS
    {
        return None;
    }
    let mut order = params.reconciled_fx_rack_order();
    let dst_slot = order.first_free_slot(to_bus)?;
    let snap = capture_slot(&params.fx_bus_slots(from_bus)[from_slot]);
    if snap.ty == FxTypeParam::Off {
        return None;
    }
    let ty: FxType = snap.ty.into();
    let stk = snap.stk.clamp(1, 4) as usize;

    let setter = ParamSetter::new(gui_context);
    params.store_fx_bands(
        to_bus,
        dst_slot,
        *params.fx_curve_bank().bands(from_bus, from_slot),
    );
    params.store_fx_curve(
        to_bus,
        dst_slot,
        *params.fx_curve_bank().slot(from_bus, from_slot),
    );
    params.store_fx_eq_slot(
        to_bus,
        dst_slot,
        *params.fx_eq_bank().slot(from_bus, from_slot),
    );
    write_slot(&setter, &params.fx_bus_slots(to_bus)[dst_slot], snap);
    if let Ok(mut guard) = params.fx_conv_ir_paths().lock() {
        let src_key = super::params::conv_slot_key(from_bus, from_slot);
        let dst_key = super::params::conv_slot_key(to_bus, dst_slot);
        if let Some(path) = guard.remove(&src_key) {
            guard.insert(dst_key, path);
        } else {
            guard.remove(&dst_key);
        }
    }
    mod_ui
        .conv_bank()
        .set_slot_impulse(from_bus * NUM_FX_SLOTS + from_slot, None);
    mod_ui.copy_fx_ui_state(from_bus, from_slot, to_bus, dst_slot);
    remap_mod_routes(params, from_bus, from_slot, to_bus, dst_slot);

    order.remove_slot(from_bus, from_slot);
    order.insert_at(to_bus, to_pos, dst_slot);
    params.store_order(order);

    params.reset_fx_curve(from_bus, from_slot, FxTypeParam::Off);
    params.store_fx_eq_slot(from_bus, from_slot, Default::default());
    write_slot_defaults_for_type(
        &setter,
        &params.fx_bus_slots(from_bus)[from_slot],
        FxTypeParam::Off,
        true,
    );
    mod_ui.set_fx_eq_subtab(from_bus, from_slot, false);
    mod_ui.set_fx_mb_tab(from_bus, from_slot, 0);
    mod_ui.set_fx_collapsed(from_bus, from_slot, false);

    mod_ui
        .fx_swap_queue()
        .provision_slot(to_bus, dst_slot, ty, stk);
    mod_ui
        .fx_swap_queue()
        .provision_slot(from_bus, from_slot, FxType::Off, 0);
    if ty == FxType::Convolution {
        mod_ui.conv_bank().request_sync();
    }
    Some(dst_slot)
}

/// Duplicates an FX unit into `(to_bus, to_pos)`, cloning all parameters, `STK`, UI state,
/// AND cloning all active `ModMatrix` routes targeting the source unit!
pub(crate) fn duplicate_fx_unit<P: FxRackParams>(
    params: &Arc<P>,
    gui_context: &dyn GuiContext,
    mod_ui: &Arc<dyn FxRackHost<Params = P>>,
    from_bus: usize,
    from_slot: usize,
    to_bus: usize,
    to_pos: usize,
) -> Option<usize> {
    if from_bus >= NUM_FX_BUSES || to_bus >= NUM_FX_BUSES || from_slot >= NUM_FX_SLOTS {
        return None;
    }
    let mut order = params.reconciled_fx_rack_order();
    let dst_slot = order.first_free_slot(to_bus)?;
    let snap = capture_slot(&params.fx_bus_slots(from_bus)[from_slot]);
    if snap.ty == FxTypeParam::Off {
        return None;
    }
    let ty: FxType = snap.ty.into();
    let stk = snap.stk.clamp(1, 4) as usize;

    let setter = ParamSetter::new(gui_context);
    params.store_fx_bands(
        to_bus,
        dst_slot,
        *params.fx_curve_bank().bands(from_bus, from_slot),
    );
    params.store_fx_curve(
        to_bus,
        dst_slot,
        *params.fx_curve_bank().slot(from_bus, from_slot),
    );
    params.store_fx_eq_slot(
        to_bus,
        dst_slot,
        *params.fx_eq_bank().slot(from_bus, from_slot),
    );
    write_slot(&setter, &params.fx_bus_slots(to_bus)[dst_slot], snap);
    if let Ok(mut guard) = params.fx_conv_ir_paths().lock() {
        let src_key = super::params::conv_slot_key(from_bus, from_slot);
        let dst_key = super::params::conv_slot_key(to_bus, dst_slot);
        if let Some(path) = guard.get(&src_key).cloned() {
            guard.insert(dst_key, path);
        } else {
            guard.remove(&dst_key);
        }
    }
    mod_ui.copy_fx_ui_state(from_bus, from_slot, to_bus, dst_slot);
    clone_mod_routes(params, from_bus, from_slot, to_bus, dst_slot);

    order.insert_at(to_bus, to_pos, dst_slot);
    params.store_order(order);

    mod_ui
        .fx_swap_queue()
        .provision_slot(to_bus, dst_slot, ty, stk);
    if ty == FxType::Convolution {
        mod_ui.conv_bank().request_sync();
    }
    Some(dst_slot)
}

pub(crate) fn set_lane_all_bypassed<P: FxRackParams>(
    params: &Arc<P>,
    gui_context: &dyn GuiContext,
    bus: usize,
    bypassed: bool,
) {
    if bus >= NUM_FX_BUSES {
        return;
    }
    let order = params.reconciled_fx_rack_order();
    let setter = ParamSetter::new(gui_context);
    for &slot_u8 in order.active_slots(bus) {
        let s = &params.fx_bus_slots(bus)[slot_u8 as usize];
        setter.begin_set_parameter(&s.enabled);
        setter.set_parameter(&s.enabled, !bypassed);
        setter.end_set_parameter(&s.enabled);
    }
}

pub(crate) fn clear_lane<P: FxRackParams>(
    params: &Arc<P>,
    gui_context: &dyn GuiContext,
    mod_ui: &Arc<dyn FxRackHost<Params = P>>,
    bus: usize,
) {
    if bus >= NUM_FX_BUSES {
        return;
    }
    let order = params.reconciled_fx_rack_order();
    let active: Vec<usize> = order
        .active_slots(bus)
        .iter()
        .map(|&s| s as usize)
        .collect();
    for slot in active {
        remove_fx_slot(params, gui_context, mod_ui, bus, slot);
    }
}

pub(crate) fn set_fx_bus_topology<P: FxRackParams>(
    params: &Arc<P>,
    gui_context: &Arc<dyn GuiContext>,
    topo: FxBusTopologyParam,
) {
    let setter = ParamSetter::new(gui_context.as_ref());
    setter.begin_set_parameter(params.fx_bus_topology());
    setter.set_parameter(params.fx_bus_topology(), topo);
    setter.end_set_parameter(params.fx_bus_topology());
}

#[inline]
pub(crate) fn lane_target_label(target: u8) -> &'static str {
    match target {
        1 => "-> B",
        2 => "-> C",
        _ => "-> MST",
    }
}

#[inline]
pub(crate) fn lane_name(bus: usize) -> &'static str {
    match bus {
        0 => "BUS A",
        1 => "BUS B",
        _ => "BUS C",
    }
}
