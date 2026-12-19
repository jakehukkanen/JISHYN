use super::{FxRackHost, FxRackParams};
use crate::scopes::{FxSlotScopeSnapshot, MbBandScopeSnapshot};
use jishyn_dsp::mod_matrix::{FX_SCOPE_LEN, ModDestination};
use std::sync::Arc;
/// Builds a snapshot of a JISHYN FX rack slot for `crate::scopes::FxSlotVisualizer`.
pub(crate) fn slot_scope_snapshot<P: FxRackParams>(
    bus_idx: usize,
    slot_idx: usize,
    params: &Arc<P>,
    mod_ui: &Arc<dyn FxRackHost<Params = P>>,
) -> FxSlotScopeSnapshot {
    let slot = &params.fx_bus_slots(bus_idx)[slot_idx];
    let tel = mod_ui.telemetry();
    let mut pre = [0.0_f32; FX_SCOPE_LEN];
    let mut post = [0.0_f32; FX_SCOPE_LEN];
    let activity = tel
        .fx_scope(bus_idx, slot_idx)
        .read_snapshot(&mut pre, &mut post);

    let fx_type: jishyn_dsp::FxType = slot.fx_type.value().into();
    let eff_p = [
        (slot.p1.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 0)))
        .clamp(0.0, 1.0),
        (slot.p2.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 1)))
        .clamp(0.0, 1.0),
        if fx_type.is_lookahead_param(2) {
            slot.p3.value()
        } else {
            (slot.p3.value()
                + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 2)))
            .clamp(0.0, 1.0)
        },
        (slot.p4.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 3)))
        .clamp(0.0, 1.0),
    ];
    let eff_eq = [
        (slot.p5.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 4)))
        .clamp(0.0, 1.0),
        (slot.p6.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 5)))
        .clamp(0.0, 1.0),
        (slot.p7.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 6)))
        .clamp(0.0, 1.0),
        (slot.p8.value()
            + tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, 7)))
        .clamp(0.0, 1.0),
    ];

    let (conv_has_ir, conv_ir_secs, conv_waveform) = if fx_type == jishyn_dsp::FxType::Convolution {
        let info = mod_ui
            .conv_bank()
            .ui_info(bus_idx * jishyn_dsp::NUM_FX_SLOTS + slot_idx);
        (info.has_ir, info.duration_secs, info.waveform_env)
    } else {
        (false, 0.0, [0.0; jishyn_dsp::CONV_WAVEFORM_BINS])
    };

    FxSlotScopeSnapshot {
        enabled: slot.enabled.value(),
        fx_type,
        stack: slot.stack.value().clamp(1, 4) as u8,
        eff_p,
        eff_eq,
        filter_mode: slot.filter_mode.value().into(),
        filter_slope: slot.filter_slope.value().into(),
        diopser_stages_idx: slot.diopser_stages.value().to_index() as usize,
        sample_rate: params.scope_rate(),
        phaser_invert: slot.phaser_invert.value(),
        phaser_poles_idx: slot.phaser_poles.value().to_index() as usize,
        tube_res_filter_enabled: slot.tube_res_filter_enabled.value(),
        distortion_mode: slot.distortion_mode.value().into(),
        dirty_lfo: slot.tube_res_dirty_lfo.value(),
        mb_xover_p1: slot.p1.value(),
        mb_xover_p2: slot.p2.value(),
        mb_tab: mod_ui.fx_mb_tab(bus_idx, slot_idx),
        mb_bands: std::array::from_fn(|b| {
            let mb = &slot.mb_bands[b];
            let base = 4 + b * 4;
            let drv_off =
                tel.dest_offset(ModDestination::fx_bus_slot_param(bus_idx, slot_idx, base));
            let lvl_off = tel.dest_offset(ModDestination::fx_bus_slot_param(
                bus_idx,
                slot_idx,
                base + 2,
            ));
            MbBandScopeSnapshot {
                enabled: mb.enabled.value(),
                solo: mb.solo.value(),
                drive: (mb.drive.value() + drv_off).clamp(0.0, 1.0),
                level: (mb.level.value() + lvl_off).clamp(0.0, 1.0),
            }
        }),
        pre,
        post,
        activity,
        ott_band_deltas: tel.fx_scope(bus_idx, slot_idx).read_band_deltas(),
        talk_wah_bright: slot.talk_wah_bright.value(),
        freq_shift_keytrack: slot.freq_shift_keytrack.value(),
        freq_shift_bands: [
            slot.freq_shift_low.value(),
            slot.freq_shift_mid.value(),
            slot.freq_shift_high.value(),
        ],
        conv_has_ir,
        conv_ir_secs,
        conv_waveform,
    }
}
