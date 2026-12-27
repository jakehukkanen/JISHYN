//! `jishyn-ui` FX Unit trait adapters bridging `P` slots to shared FX Unit views.

use super::{FxRackHost, FxRackParams};
use std::sync::Arc;

use crate::fx_units::{
    ChorusUnitParams, ClipperUnitParams, ConvolutionIrHost, ConvolutionUnitParams,
    DiopserUnitParams, DistortionUnitParams, EightKnobUnitParams, FilterUnitParams,
    FreqShifterUnitParams, FxSubTabHost, LimiterUnitParams, MultibandDistUnitParams,
    MultibandTabHost, OttUnitParams, PhaserUnitParams, ReverbTabHost, ReverbUnitParams,
    TalkWahUnitParams, TubeResonatorUnitParams, UtilityUnitParams, build_chorus_fx_unit_body,
    build_clipper_fx_unit_body, build_convolution_fx_unit_body, build_diopser_fx_unit_body,
    build_distortion_fx_unit_body, build_filter_fx_unit_body, build_freq_shifter_fx_unit_body,
    build_limiter_fx_unit_body, build_multiband_dist_fx_unit_body, build_ott_fx_unit_body,
    build_phaser_fx_unit_body, build_reverb_fx_unit_body, build_tabbed_fx_unit_body,
    build_talk_wah_fx_unit_body, build_tube_res_fx_unit_body, build_utility_fx_unit_body,
};
use jishyn_dsp::FxType;
use jishyn_dsp::mod_matrix::ModDestination;
use nih_plug::prelude::{BoolParam, EnumParam, FloatParam, GuiContext};
use nih_plug_vizia::vizia::prelude::*;

use super::scopes::slot_scope_snapshot;

use super::params::{
    DiopserStagesParam, DistortionModeParam, FilterModeParam, FxFilterSlopeParam, PhaserPolesParam,
};
use crate::tokens;

fn slot_mod_targets<const N: usize>(
    host: &dyn FxRackHost<Params = impl FxRackParams>,
    bus: usize,
    slot: usize,
) -> Option<([ModDestination; N], super::ModHook, u8)> {
    let hook = host.active_mod_hook()?;
    let destinations = std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus, slot, k));
    Some((destinations, hook, 0))
}

struct RackSubTabHost<P: FxRackParams> {
    bus_idx: usize,
    slot_idx: usize,
    mod_ui: Arc<dyn FxRackHost<Params = P>>,
}

impl<P: FxRackParams> FxSubTabHost for RackSubTabHost<P> {
    fn is_subtab(&self) -> bool {
        self.mod_ui.fx_eq_subtab(self.bus_idx, self.slot_idx)
    }
    fn set_subtab(&self, subtab: bool) {
        self.mod_ui
            .set_fx_eq_subtab(self.bus_idx, self.slot_idx, subtab);
    }
}

pub(super) fn build_fx_unit_body<P: FxRackParams>(
    cx: &mut Context,
    fx_type: FxType,
    bus_idx: usize,
    slot_idx: usize,
    p_unit: Arc<P>,
    g_unit: Arc<dyn GuiContext>,
    m_unit: Arc<dyn FxRackHost<Params = P>>,
) {
    if fx_type == FxType::MultibandComp {
        let panel = mb_comp_panel(m_unit, g_unit, bus_idx, slot_idx, 0);
        crate::fx_units::multiband_comp::build_mb_comp_fx_unit(cx, &panel, bus_idx, slot_idx);
        return;
    }
    if fx_type == FxType::Comp {
        let panel = comp_panel(m_unit, g_unit, bus_idx, slot_idx, 0);
        crate::fx_units::comp::build_comp_fx_unit(cx, &panel, bus_idx, slot_idx);
        return;
    }
    if fx_type == FxType::ParametricEq {
        VStack::new(cx, |cx| {
            let panel = eq_panel(cx, m_unit, g_unit, bus_idx, slot_idx, 0);
            crate::fx_units::parametric_eq::build_parametric_eq_fx_unit_body(
                cx, &panel, bus_idx, slot_idx,
            );
        })
        .height(Auto);
        return;
    }
    if fx_type == FxType::Color {
        let panel = color_panel(m_unit, g_unit, bus_idx, slot_idx, 0);
        crate::fx_units::build_color_fx_unit_body(cx, &panel, bus_idx, slot_idx);
        return;
    }
    if fx_type == FxType::Utility {
        #[derive(Clone, Copy)]
        struct RackUtilitySlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> UtilityUnitParams<P> for RackUtilitySlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn width<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p1
            }
            fn pan<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p2
            }
            fn gain<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p3
            }
            fn mix<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p4
            }
            fn inv_l<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].utility_inv_l
            }
            fn inv_r<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].utility_inv_r
            }
        }
        build_utility_fx_unit_body(
            cx,
            P::params_lens(),
            p_unit,
            g_unit,
            RackUtilitySlotParams { bus_idx, slot_idx },
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::JSatClipper {
        #[derive(Clone, Copy)]
        struct RackClipperSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> ClipperUnitParams<P> for RackClipperSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn pcm<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].clipper_pcm
            }
            fn dc_block<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].clipper_dc_block
            }
            fn param<'a>(&self, p: &'a P, idx: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
            }
        }
        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        build_clipper_fx_unit_body(
            cx,
            P::params_lens(),
            p_unit,
            g_unit,
            RackClipperSlotParams { bus_idx, slot_idx },
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::Ott {
        #[derive(Clone, Copy)]
        struct RackOttSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> OttUnitParams<P> for RackOttSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn param<'a>(&self, p: &'a P, idx: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
            }
        }
        let tab_host = Arc::new(RackSubTabHost {
            bus_idx,
            slot_idx,
            mod_ui: m_unit.clone(),
        });
        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        build_ott_fx_unit_body(
            cx,
            P::params_lens(),
            P::mod_ui_rev_lens(),
            p_unit,
            RackOttSlotParams { bus_idx, slot_idx },
            tab_host,
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::Phaser {
        #[derive(Clone, Copy)]
        struct RackPhaserSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> PhaserUnitParams<P> for RackPhaserSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn invert<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].phaser_invert
            }
            fn poles<'a>(&self, p: &'a P) -> &'a EnumParam<PhaserPolesParam> {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].phaser_poles
            }
            fn param<'a>(&self, p: &'a P, idx: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
            }
        }
        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        let tab_host = Arc::new(RackSubTabHost {
            bus_idx,
            slot_idx,
            mod_ui: m_unit.clone(),
        });
        build_phaser_fx_unit_body(
            cx,
            P::params_lens(),
            P::mod_ui_rev_lens(),
            p_unit,
            g_unit,
            RackPhaserSlotParams { bus_idx, slot_idx },
            tab_host,
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::Distortion {
        #[derive(Clone, Copy)]
        struct RackDistortionSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> DistortionUnitParams<P> for RackDistortionSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn mode<'a>(&self, p: &'a P) -> &'a EnumParam<DistortionModeParam> {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].distortion_mode
            }
            fn param<'a>(&self, p: &'a P, idx: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
            }
        }
        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        build_distortion_fx_unit_body(
            cx,
            P::params_lens(),
            p_unit,
            g_unit,
            RackDistortionSlotParams { bus_idx, slot_idx },
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::TalkWah {
        #[derive(Clone, Copy)]
        struct RackTalkWahSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> TalkWahUnitParams<P> for RackTalkWahSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn param<'a>(&self, p: &'a P, i: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(i)
            }
            fn bright<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].talk_wah_bright
            }
        }
        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        build_talk_wah_fx_unit_body(
            cx,
            P::params_lens(),
            p_unit,
            g_unit,
            RackTalkWahSlotParams { bus_idx, slot_idx },
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::FreqShifter {
        #[derive(Clone, Copy)]
        struct RackFreqShifterSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> FreqShifterUnitParams<P> for RackFreqShifterSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn coarse<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p1
            }
            fn fine<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p2
            }
            fn mix<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p3
            }
            fn low_xover<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p4
            }
            fn high_xover<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p5
            }
            fn keytrack<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].freq_shift_keytrack
            }
            fn band_enabled<'a>(&self, p: &'a P, band: usize) -> &'a BoolParam {
                let s = &p.fx_bus_slots(self.bus_idx)[self.slot_idx];
                match band {
                    0 => &s.freq_shift_low,
                    1 => &s.freq_shift_mid,
                    _ => &s.freq_shift_high,
                }
            }
        }
        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        build_freq_shifter_fx_unit_body(
            cx,
            P::params_lens(),
            p_unit,
            g_unit,
            RackFreqShifterSlotParams { bus_idx, slot_idx },
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::Diopser {
        #[derive(Clone, Copy)]
        struct RackDiopserSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> DiopserUnitParams<P> for RackDiopserSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn stages<'a>(&self, p: &'a P) -> &'a EnumParam<DiopserStagesParam> {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].diopser_stages
            }
            fn param<'a>(&self, p: &'a P, idx: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
            }
        }
        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        build_diopser_fx_unit_body(
            cx,
            P::params_lens(),
            p_unit,
            g_unit,
            RackDiopserSlotParams { bus_idx, slot_idx },
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::Chorus {
        #[derive(Clone, Copy)]
        struct RackChorusSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> ChorusUnitParams<P> for RackChorusSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn sync<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].chorus_sync
            }
            fn param<'a>(&self, p: &'a P, idx: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
            }
        }
        let tab_host = Arc::new(RackSubTabHost {
            bus_idx,
            slot_idx,
            mod_ui: m_unit.clone(),
        });
        build_chorus_fx_unit_body(
            cx,
            P::params_lens(),
            P::mod_ui_rev_lens(),
            p_unit,
            g_unit,
            RackChorusSlotParams { bus_idx, slot_idx },
            tab_host,
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::Reverb {
        #[derive(Clone, Copy)]
        struct RackReverbSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> ReverbUnitParams<P> for RackReverbSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn freeze<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].reverb_freeze
            }
            fn param<'a>(&self, p: &'a P, idx: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
            }
        }
        struct RackReverbTabHost<P: FxRackParams> {
            bus_idx: usize,
            slot_idx: usize,
            mod_ui: Arc<dyn FxRackHost<Params = P>>,
        }
        impl<P: FxRackParams> ReverbTabHost for RackReverbTabHost<P> {
            fn reverb_tab(&self) -> u8 {
                self.mod_ui.fx_mb_tab(self.bus_idx, self.slot_idx)
            }
            fn set_reverb_tab(&self, tab: u8) {
                self.mod_ui.set_fx_mb_tab(self.bus_idx, self.slot_idx, tab);
            }
        }
        let tab_host = Arc::new(RackReverbTabHost {
            bus_idx,
            slot_idx,
            mod_ui: m_unit.clone(),
        });
        build_reverb_fx_unit_body(
            cx,
            P::params_lens(),
            P::mod_ui_rev_lens(),
            p_unit,
            g_unit,
            RackReverbSlotParams { bus_idx, slot_idx },
            tab_host,
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if matches!(fx_type, FxType::Delay | FxType::Flanger) {
        #[derive(Clone, Copy)]
        struct RackEightKnobSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> EightKnobUnitParams<P> for RackEightKnobSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn param<'a>(&self, p: &'a P, idx: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
            }
        }
        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        let tab_host = Arc::new(RackSubTabHost {
            bus_idx,
            slot_idx,
            mod_ui: m_unit.clone(),
        });
        let (sub_lbl, sub_bipolar) = if fx_type == FxType::Flanger {
            ("MOD", [true, false, false, false])
        } else {
            ("EQ", [false; 4])
        };
        build_tabbed_fx_unit_body(
            cx,
            fx_type,
            sub_lbl,
            sub_bipolar,
            P::params_lens(),
            P::mod_ui_rev_lens(),
            p_unit,
            RackEightKnobSlotParams { bus_idx, slot_idx },
            tab_host,
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::Limiter {
        #[derive(Clone, Copy)]
        struct RackLimiterSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> LimiterUnitParams<P> for RackLimiterSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn true_peak<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].limiter_true_peak
            }
            fn dc_block<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].limiter_dc_block
            }
            fn param<'a>(&self, p: &'a P, idx: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
            }
        }
        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        let tab_host = Arc::new(RackSubTabHost {
            bus_idx,
            slot_idx,
            mod_ui: m_unit.clone(),
        });
        build_limiter_fx_unit_body(
            cx,
            P::params_lens(),
            P::mod_ui_rev_lens(),
            p_unit,
            g_unit,
            RackLimiterSlotParams { bus_idx, slot_idx },
            tab_host,
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::Filter {
        #[derive(Clone, Copy)]
        struct RackFilterSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> FilterUnitParams<P> for RackFilterSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn mode<'a>(&self, p: &'a P) -> &'a EnumParam<FilterModeParam> {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].filter_mode
            }
            fn slope<'a>(&self, p: &'a P) -> &'a EnumParam<FxFilterSlopeParam> {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].filter_slope
            }
            fn param<'a>(&self, p: &'a P, idx: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
            }
            fn freq2<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p5
            }
        }
        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        let filter_drive_db_flag = P::filter_drive_db_flag(cx);
        build_filter_fx_unit_body(
            cx,
            P::params_lens(),
            p_unit,
            g_unit,
            RackFilterSlotParams { bus_idx, slot_idx },
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
            filter_drive_db_flag,
        );
        return;
    }
    if fx_type == FxType::TubeResonator {
        #[derive(Clone, Copy)]
        struct RackTubeResSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> TubeResonatorUnitParams<P> for RackTubeResSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn filter_enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].tube_res_filter_enabled
            }
            fn dirty_lfo<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].tube_res_dirty_lfo
            }
            fn param<'a>(&self, p: &'a P, idx: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
            }
        }
        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        let tab_host = Arc::new(RackSubTabHost {
            bus_idx,
            slot_idx,
            mod_ui: m_unit.clone(),
        });
        build_tube_res_fx_unit_body(
            cx,
            P::params_lens(),
            P::mod_ui_rev_lens(),
            p_unit,
            g_unit,
            RackTubeResSlotParams { bus_idx, slot_idx },
            tab_host,
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::MultibandDist {
        #[derive(Clone, Copy)]
        struct RackMbDistSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> MultibandDistUnitParams<P> for RackMbDistSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn low_xover<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p1
            }
            fn high_xover<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p2
            }
            fn out_gain<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p3
            }
            fn mix<'a>(&self, p: &'a P) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p4
            }
            fn band_enabled<'a>(&self, p: &'a P, band: usize) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].enabled
            }
            fn band_solo<'a>(&self, p: &'a P, band: usize) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].solo
            }
            fn band_mode<'a>(&self, p: &'a P, band: usize) -> &'a EnumParam<DistortionModeParam> {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].mode
            }
            fn band_drive<'a>(&self, p: &'a P, band: usize) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].drive
            }
            fn band_bias<'a>(&self, p: &'a P, band: usize) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].bias
            }
            fn band_level<'a>(&self, p: &'a P, band: usize) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].level
            }
            fn band_mix<'a>(&self, p: &'a P, band: usize) -> &'a FloatParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].mix
            }
        }
        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        let tab_host = Arc::new(RackMbTabHost {
            bus_idx,
            slot_idx,
            mod_ui: m_unit.clone(),
        });
        build_multiband_dist_fx_unit_body(
            cx,
            P::params_lens(),
            P::mod_ui_rev_lens(),
            p_unit,
            g_unit,
            RackMbDistSlotParams { bus_idx, slot_idx },
            tab_host,
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
        );
        return;
    }
    if fx_type == FxType::Convolution {
        #[derive(Clone, Copy)]
        struct RackConvolutionSlotParams {
            bus_idx: usize,
            slot_idx: usize,
        }
        impl<P: FxRackParams> ConvolutionUnitParams<P> for RackConvolutionSlotParams {
            fn enabled<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
            }
            fn reverse<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].conv_reverse
            }
            fn normalize<'a>(&self, p: &'a P) -> &'a BoolParam {
                &p.fx_bus_slots(self.bus_idx)[self.slot_idx].conv_normalize
            }
            fn param<'a>(&self, p: &'a P, idx: usize) -> &'a FloatParam {
                p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
            }
        }
        struct RackConvolutionIrHost<P> {
            bus_idx: usize,
            slot_idx: usize,
            params: Arc<P>,
            mod_ui: Arc<dyn FxRackHost<Params = P>>,
        }
        impl<P: FxRackParams> ConvolutionIrHost for RackConvolutionIrHost<P> {
            fn active_ir_label(&self) -> String {
                let flat = self.bus_idx * jishyn_dsp::NUM_FX_SLOTS + self.slot_idx;
                let info = self.mod_ui.conv_bank().ui_info(flat);
                if info.has_ir {
                    return info.name;
                }
                let key = super::params::conv_slot_key(self.bus_idx, self.slot_idx);
                if let Ok(guard) = self.params.fx_conv_ir_paths().lock() {
                    if let Some(path_str) = guard.get(&key).filter(|s| !s.trim().is_empty()) {
                        if let Some(stem) = std::path::Path::new(path_str)
                            .file_stem()
                            .and_then(|s| s.to_str())
                        {
                            return stem.to_string();
                        }
                    }
                }
                "<None>".to_string()
            }
            fn active_ir_duration_secs(&self) -> f32 {
                let flat = self.bus_idx * jishyn_dsp::NUM_FX_SLOTS + self.slot_idx;
                self.mod_ui.conv_bank().ui_info(flat).duration_secs
            }
            fn impulse_tree(&self) -> crate::controls::DirectoryTree {
                self.mod_ui.impulses_tree_snapshot()
            }
            fn expanded_folder(&self) -> Option<String> {
                self.mod_ui.expanded_ir_folder_snapshot()
            }
            fn open_folder(&self, cx: &mut EventContext, rel_path: &str) {
                cx.emit(super::FxRackEvent::OpenIrFolder(rel_path.to_string()));
            }
            fn toggle_folder(&self, cx: &mut EventContext, rel_path: &str) {
                cx.emit(super::FxRackEvent::ToggleIrFolder(rel_path.to_string()));
            }
            fn clear_ir(&self, cx: &mut EventContext) {
                cx.emit(super::FxRackEvent::ClearConvIr(self.bus_idx, self.slot_idx));
            }
            fn browse_ir_file(&self, cx: &mut EventContext) {
                cx.emit(super::FxRackEvent::BrowseConvIr(
                    self.bus_idx,
                    self.slot_idx,
                ));
            }
            fn select_ir_entry(
                &self,
                cx: &mut EventContext,
                entry: &crate::controls::DirectoryFileEntry,
            ) {
                cx.emit(super::FxRackEvent::SetConvIr(
                    self.bus_idx,
                    self.slot_idx,
                    entry.path.to_string_lossy().into_owned(),
                ));
            }
            fn step_ir(&self, cx: &mut EventContext, delta: i32) {
                cx.emit(super::FxRackEvent::StepConvIr(
                    self.bus_idx,
                    self.slot_idx,
                    delta,
                ));
            }
        }

        let p_scope = p_unit.clone();
        let m_scope = m_unit.clone();
        let tab_host = Arc::new(RackSubTabHost {
            bus_idx,
            slot_idx,
            mod_ui: m_unit.clone(),
        });
        let ir_host = Arc::new(RackConvolutionIrHost {
            bus_idx,
            slot_idx,
            params: p_unit.clone(),
            mod_ui: m_unit.clone(),
        });
        build_convolution_fx_unit_body(
            cx,
            P::params_lens(),
            P::mod_ui_rev_lens(),
            P::mod_val_rev_lens(),
            P::impulses_dir_rev_lens(),
            p_unit,
            g_unit,
            RackConvolutionSlotParams { bus_idx, slot_idx },
            tab_host,
            ir_host,
            slot_mod_targets(m_unit.as_ref(), bus_idx, slot_idx),
            move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
            tokens::KNOB_FX_UNIT_2X2,
        );
    }
}

use crate::fx_units::comp::{CompControls, CompPanel, CompUnitParams};
use crate::fx_units::{
    PitchClassStateParam as State,
    color::{ColorControls, ColorMeterSource, ColorPanel, ColorUnitParams},
    color_scales::{self, Notes},
};
struct RackMbTabHost<P: FxRackParams> {
    bus_idx: usize,
    slot_idx: usize,
    mod_ui: Arc<dyn FxRackHost<Params = P>>,
}
impl<P: FxRackParams> MultibandTabHost for RackMbTabHost<P> {
    fn mb_tab(&self) -> u8 {
        self.mod_ui.fx_mb_tab(self.bus_idx, self.slot_idx)
    }
    fn set_mb_tab(&self, tab: u8) {
        self.mod_ui.set_fx_mb_tab(self.bus_idx, self.slot_idx, tab);
    }
}
use crate::fx_units::multiband_comp::{MbCompPanel, MbCompUnitParams, band_target};
#[derive(Clone, Copy)]
pub(super) struct MbSlot(usize, usize);
pub(super) fn mb_comp_panel<P: FxRackParams>(
    host: Arc<dyn FxRackHost<Params = P>>,
    gui: Arc<dyn GuiContext>,
    bus: usize,
    slot: usize,
    tag: u8,
) -> Arc<MbCompPanel<P, MbSlot>> {
    Arc::new(MbCompPanel {
        params: host.params(),
        gui,
        adapter: MbSlot(bus, slot),
        tabs: Some(Arc::new(RackMbTabHost {
            bus_idx: bus,
            slot_idx: slot,
            mod_ui: host.clone(),
        })),
        meters: host.telemetry().mbc_telemetry(bus, slot).clone(),
        targets: slot_mod_targets(host.as_ref(), bus, slot).map(|(d, h, _)| (d, h, tag)),
    })
}
impl<P: FxRackParams> MbCompUnitParams<P> for MbSlot {
    fn lens() -> impl Lens<Target = Arc<P>> + Clone {
        P::params_lens()
    }
    fn count(self, p: &P) -> &EnumParam<super::params::MbBandCountParam> {
        &p.fx_bus_slots(self.0)[self.1].mbc_n
    }
    fn global(self, p: &P, k: usize) -> &FloatParam {
        p.fx_bus_slots(self.0)[self.1].param_at(k)
    }
    fn band(self, p: &P, i: usize) -> jishyn_dsp::MbBandSettings {
        p.fx_curve_bank().bands(self.0, self.1)[i]
    }
    fn write(self, p: &P, i: usize, b: jishyn_dsp::MbBandSettings, _: &dyn GuiContext) {
        let mut bands = *p.fx_curve_bank().bands(self.0, self.1);
        bands[i] = b;
        p.store_fx_bands(self.0, self.1, bands);
    }
    fn knob(self, p: &P, i: usize, k: usize) -> Option<&FloatParam> {
        band_target(i, k).map(|idx| self.global(p, idx))
    }
}
#[derive(Clone, Copy)]
pub(super) struct CompSlot(usize, usize);
pub(super) fn comp_panel<P: FxRackParams>(
    host: Arc<dyn FxRackHost<Params = P>>,
    gui: Arc<dyn GuiContext>,
    bus: usize,
    slot: usize,
    tag: u8,
) -> Arc<CompPanel<P, CompSlot>> {
    Arc::new(CompPanel {
        params: host.params(),
        gui,
        adapter: CompSlot(bus, slot),
        meters: host.telemetry().comp_telemetry(bus, slot).clone(),
        targets: slot_mod_targets(host.as_ref(), bus, slot).map(|(d, h, _)| (d, h, tag)),
    })
}
impl<P: FxRackParams> CompUnitParams<P> for CompSlot {
    fn lens() -> impl Lens<Target = Arc<P>> + Clone {
        P::params_lens()
    }
    fn controls(self, p: &P) -> CompControls<'_> {
        let s = &p.fx_bus_slots(self.0)[self.1];
        CompControls {
            enabled: &s.enabled,
            mode: &s.comp_mode,
            polarity: &s.comp_polarity,
            dc: &s.comp_dc_block,
            filter: &s.comp_sc_filter,
            external: None,
            values: std::array::from_fn(|i| s.param_at(i)),
        }
    }
    fn curve(self, p: &P) -> jishyn_dsp::TransferCurve {
        *p.fx_curve_bank().slot(self.0, self.1)
    }
    fn write(self, p: &P, curve: jishyn_dsp::TransferCurve) {
        p.store_fx_curve(self.0, self.1, curve)
    }
}

#[derive(Clone, Copy)]
pub(super) struct ColorSlot(usize, usize);
struct RackMeters<P: FxRackParams>(Arc<dyn FxRackHost<Params = P>>, ColorSlot);
impl<P: FxRackParams> ColorMeterSource for RackMeters<P> {
    fn meters(&self) -> &jishyn_dsp::ColorTelemetry {
        self.0.color_telemetry(self.1.0, self.1.1)
    }
}
pub(super) fn color_panel<P: FxRackParams>(
    host: Arc<dyn FxRackHost<Params = P>>,
    gui: Arc<dyn GuiContext>,
    bus: usize,
    slot: usize,
    tag: u8,
) -> Arc<ColorPanel<P, ColorSlot>> {
    let a = ColorSlot(bus, slot);
    let targets = slot_mod_targets(host.as_ref(), bus, slot).map(|(d, h, _)| (d, h, tag));
    ColorPanel::new(
        host.params(),
        gui,
        a,
        Arc::new(RackMeters(host, a)),
        targets,
    )
}
impl<P: FxRackParams> ColorUnitParams<P> for ColorSlot {
    fn lens() -> impl Lens<Target = Arc<P>> + Clone {
        P::params_lens()
    }
    fn revision() -> impl Lens<Target = u64> + Clone {
        P::mod_val_rev_lens()
    }
    fn slot(self) -> Option<(usize, usize)> {
        Some((self.0, self.1))
    }
    fn controls(self, p: &P) -> ColorControls<'_> {
        let s = &p.fx_bus_slots(self.0)[self.1];
        ColorControls {
            enabled: &s.enabled,
            resolution: &s.color_res,
            root_key: &s.color_key,
            mode: &s.color_mode,
            midi_mode: &s.color_midi,
            formant_snap: &s.color_formant_snap,
            gate_mute: &s.color_gate_mute,
            values: std::array::from_fn(|i| s.param_at(i)),
        }
    }
    fn notes(self, p: &P) -> Notes {
        let s = &p.fx_bus_slots(self.0)[self.1];
        jishyn_dsp::notes_from_masks(
            s.color_active_mask.value() as u16,
            s.color_suppress_mask.value() as u16,
        )
        .map(|state| match state {
            jishyn_dsp::PitchClassState::Active => State::Active,
            jishyn_dsp::PitchClassState::Suppress => State::Suppress,
            _ => State::Remap,
        })
    }
    fn write(self, p: &P, setter: &nih_plug::prelude::ParamSetter, notes: Notes) {
        let s = &p.fx_bus_slots(self.0)[self.1];
        for (param, state) in [
            (&s.color_active_mask, State::Active),
            (&s.color_suppress_mask, State::Suppress),
        ] {
            let mask = notes
                .iter()
                .enumerate()
                .fold(0, |mask, (i, n)| mask | (((*n == state) as i32) << i));
            if mask != param.value() {
                setter.begin_set_parameter(param);
                setter.set_parameter(param, mask);
                setter.end_set_parameter(param);
            }
        }
    }
    fn scale_trigger(self, cx: &mut Context, p: Arc<P>) {
        crate::controls::build_dropdown_trigger_labels(
            cx,
            super::popout::ScaleDialog::user.map(move |user| {
                let notes = color_scales::rotated(
                    self.notes(p.as_ref()),
                    self.controls(p.as_ref()).root_key.value() as usize,
                    0,
                );
                color_scales::display(&notes, user)
            }),
        );
    }
    fn save_scale(self, cx: &mut EventContext, notes: Notes) {
        cx.emit(super::popout::SaveScale::Open(notes));
    }
}

use crate::fx_units::parametric_eq::{
    ParametricEqMeterSource, ParametricEqPanel, ParametricEqUnitParams,
};
use jishyn_dsp::{EqBandParams, EqPhaseMode, EqProcessParams, EqTelemetry, apply_eq_mod_offsets};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

pub(super) struct RackParametricEqAdapter<P: FxRackParams> {
    host: Arc<dyn FxRackHost<Params = P>>,
    params: Arc<P>,
    bus: usize,
    slot: usize,
    tag: u8,
    tilt: AtomicUsize,
    range: AtomicUsize,
}
#[derive(Lens)]
struct RackEqModel<P: FxRackParams> {
    adapter: Arc<RackParametricEqAdapter<P>>,
}
impl<P: FxRackParams> Model for RackEqModel<P> {}
pub(super) fn eq_panel<P: FxRackParams>(
    cx: &mut Context,
    host: Arc<dyn FxRackHost<Params = P>>,
    gui: Arc<dyn GuiContext>,
    bus: usize,
    slot: usize,
    tag: u8,
) -> Arc<ParametricEqPanel<RackParametricEqAdapter<P>>> {
    let adapter = Arc::new(RackParametricEqAdapter {
        params: host.params(),
        host,
        bus,
        slot,
        tag,
        tilt: AtomicUsize::new(crate::fx_units::EqTiltParam::Three as usize),
        range: AtomicUsize::new(crate::fx_units::EqRangeParam::R30 as usize),
    });
    RackEqModel {
        adapter: adapter.clone(),
    }
    .build(cx);
    ParametricEqPanel::new(cx, adapter.clone(), gui, adapter)
}
impl<P: FxRackParams> ParametricEqMeterSource for RackParametricEqAdapter<P> {
    fn meters(&self) -> &EqTelemetry {
        self.host.eq_telemetry(self.bus, self.slot)
    }
}
impl<P: FxRackParams> ParametricEqUnitParams for RackParametricEqAdapter<P> {
    fn lens() -> impl Lens<Target = Arc<Self>> + Clone {
        RackEqModel::<P>::adapter
    }
    fn globals(&self) -> [&FloatParam; 3] {
        let s = &self.params.fx_bus_slots(self.bus)[self.slot];
        [&s.p1, &s.p2, &s.p3]
    }
    fn band_state(&self, i: usize) -> EqBandParams {
        self.params.fx_eq_bank().slot(self.bus, self.slot).bands[i]
    }
    fn write_band(&self, i: usize, b: EqBandParams) {
        let mut c = *self.params.fx_eq_bank().slot(self.bus, self.slot);
        c.bands[i] = b;
        self.params.store_fx_eq_slot(self.bus, self.slot, c);
    }
    fn phase(&self) -> EqPhaseMode {
        self.params
            .fx_eq_bank()
            .slot(self.bus, self.slot)
            .phase_mode
    }
    fn write_phase(&self, phase: EqPhaseMode) {
        let mut c = *self.params.fx_eq_bank().slot(self.bus, self.slot);
        c.phase_mode = phase;
        self.params.store_fx_eq_slot(self.bus, self.slot, c);
    }
    fn display(&self) -> (usize, usize) {
        (self.tilt.load(Relaxed), self.range.load(Relaxed))
    }
    fn set_display(&self, tilt: bool, index: usize) {
        if tilt { &self.tilt } else { &self.range }.store(index, Relaxed)
    }
    fn mod_target(
        &self,
        band: Option<usize>,
        k: usize,
    ) -> Option<(ModDestination, super::ModHook, u8)> {
        Some((
            ModDestination::fx_bus_slot_param(
                self.bus,
                self.slot,
                band.map_or(k, |i| 3 + i * 3 + k),
            ),
            self.host.active_mod_hook()?,
            self.tag,
        ))
    }
    fn snapshot(&self) -> EqProcessParams {
        let mut p = apply_eq_mod_offsets(
            self.params.fx_eq_bank().slot(self.bus, self.slot),
            self.globals().map(|v| v.value()),
            |i| {
                self.host
                    .telemetry()
                    .dest_offset(ModDestination::fx_bus_slot_param(self.bus, self.slot, i))
            },
        );
        p.enabled = self.params.fx_bus_slots(self.bus)[self.slot]
            .enabled
            .value();
        p
    }
}
