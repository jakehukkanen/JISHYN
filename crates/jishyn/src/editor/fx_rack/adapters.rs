//! `jishyn-ui` FX Unit trait adapters bridging `JishynPluginParams` slots to shared FX Unit views.

use std::sync::Arc;

use jishyn_dsp::mod_matrix::ModDestination;
use jishyn_dsp::FxType;
use jishyn_ui::fx_units::{
    build_chorus_fx_unit_body, build_clipper_fx_unit_body, build_convolution_fx_unit_body,
    build_diopser_fx_unit_body, build_distortion_fx_unit_body, build_filter_fx_unit_body,
    build_talk_wah_fx_unit_body, build_freq_shifter_fx_unit_body, build_limiter_fx_unit_body,
    build_multiband_dist_fx_unit_body, build_ott_fx_unit_body, build_phaser_fx_unit_body,
    build_reverb_fx_unit_body, build_tabbed_fx_unit_body, build_tube_res_fx_unit_body,
    build_utility_fx_unit_body, ChorusUnitParams, ClipperUnitParams, ConvolutionIrHost,
    ConvolutionUnitParams, DiopserUnitParams, DistortionUnitParams, EightKnobUnitParams,
    FilterUnitParams, TalkWahUnitParams, FreqShifterUnitParams, FxSubTabHost, LimiterUnitParams,
    MultibandDistUnitParams, MultibandTabHost, OttUnitParams, PhaserUnitParams, ReverbTabHost,
    ReverbUnitParams, TubeResonatorUnitParams, UtilityUnitParams,
};
use nih_plug::prelude::{BoolParam, EnumParam, FloatParam, GuiContext};
use nih_plug_vizia::vizia::prelude::*;

use super::super::fx_scopes::slot_scope_snapshot;
use super::super::mod_bar::ModUiState;
use super::super::{tokens, UiData};
use crate::{
    DiopserStagesParam, DistortionModeParam, FilterModeParam, FxFilterSlopeParam,
    JishynPluginParams, PhaserPolesParam,
};

struct JishynSubTabHost {
    bus_idx: usize,
    slot_idx: usize,
    mod_ui: Arc<ModUiState>,
}

impl FxSubTabHost for JishynSubTabHost {
    fn is_subtab(&self) -> bool {
        self.mod_ui.fx_eq_subtab(self.bus_idx, self.slot_idx)
    }
    fn set_subtab(&self, subtab: bool) {
        self.mod_ui
            .set_fx_eq_subtab(self.bus_idx, self.slot_idx, subtab);
    }
}

pub(super) fn build_fx_unit_body(
    cx: &mut Context,
    fx_type: FxType,
    bus_idx: usize,
    slot_idx: usize,
    p_unit: Arc<JishynPluginParams>,
    g_unit: Arc<dyn GuiContext>,
    m_unit: Arc<ModUiState>,
) {
                if fx_type == FxType::Utility {
                    #[derive(Clone, Copy)]
                    struct JishynUtilitySlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl UtilityUnitParams<JishynPluginParams> for JishynUtilitySlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn width<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p1
                        }
                        fn pan<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p2
                        }
                        fn gain<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p3
                        }
                        fn mix<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p4
                        }
                        fn inv_l<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].utility_inv_l
                        }
                        fn inv_r<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].utility_inv_r
                        }
                    }
                    let mod_dests: [ModDestination; 4] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    build_utility_fx_unit_body(
                        cx,
                        UiData::params,
                        p_unit,
                        g_unit,
                        JishynUtilitySlotParams { bus_idx, slot_idx },
                        Some((mod_dests, m_unit, 0)),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::JSatClipper {
                    #[derive(Clone, Copy)]
                    struct JishynClipperSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl ClipperUnitParams<JishynPluginParams> for JishynClipperSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn pcm<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].clipper_pcm
                        }
                        fn dc_block<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].clipper_dc_block
                        }
                        fn param<'a>(&self, p: &'a JishynPluginParams, idx: usize) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
                        }
                    }
                    let mod_dests: [ModDestination; 4] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    build_clipper_fx_unit_body(
                        cx,
                        UiData::params,
                        p_unit,
                        g_unit,
                        JishynClipperSlotParams { bus_idx, slot_idx },
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::Ott {
                    #[derive(Clone, Copy)]
                    struct JishynOttSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl OttUnitParams<JishynPluginParams> for JishynOttSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn param<'a>(&self, p: &'a JishynPluginParams, idx: usize) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
                        }
                    }
                    let mod_dests: [ModDestination; 9] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let tab_host = Arc::new(JishynSubTabHost {
                        bus_idx,
                        slot_idx,
                        mod_ui: m_unit.clone(),
                    });
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    build_ott_fx_unit_body(
                        cx,
                        UiData::params,
                        UiData::mod_ui_rev,
                        p_unit,
                        JishynOttSlotParams { bus_idx, slot_idx },
                        tab_host,
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::Phaser {
                    #[derive(Clone, Copy)]
                    struct JishynPhaserSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl PhaserUnitParams<JishynPluginParams> for JishynPhaserSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn invert<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].phaser_invert
                        }
                        fn poles<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                        ) -> &'a EnumParam<PhaserPolesParam> {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].phaser_poles
                        }
                        fn param<'a>(&self, p: &'a JishynPluginParams, idx: usize) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
                        }
                    }
                    let mod_dests: [ModDestination; 8] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    let tab_host = Arc::new(JishynSubTabHost {
                        bus_idx,
                        slot_idx,
                        mod_ui: m_unit.clone(),
                    });
                    build_phaser_fx_unit_body(
                        cx,
                        UiData::params,
                        UiData::mod_ui_rev,
                        p_unit,
                        g_unit,
                        JishynPhaserSlotParams { bus_idx, slot_idx },
                        tab_host,
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::Distortion {
                    #[derive(Clone, Copy)]
                    struct JishynDistortionSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl DistortionUnitParams<JishynPluginParams> for JishynDistortionSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn mode<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                        ) -> &'a EnumParam<DistortionModeParam> {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].distortion_mode
                        }
                        fn param<'a>(&self, p: &'a JishynPluginParams, idx: usize) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
                        }
                    }
                    let mod_dests: [ModDestination; 4] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    build_distortion_fx_unit_body(
                        cx,
                        UiData::params,
                        p_unit,
                        g_unit,
                        JishynDistortionSlotParams { bus_idx, slot_idx },
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::TalkWah {
                    #[derive(Clone, Copy)]
                    struct JishynTalkWahSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl TalkWahUnitParams<JishynPluginParams> for JishynTalkWahSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn param<'a>(&self, p: &'a JishynPluginParams, i: usize) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(i)
                        }
                        fn bright<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].talk_wah_bright
                        }
                    }
                    let mod_dests: [ModDestination; 6] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    build_talk_wah_fx_unit_body(
                        cx,
                        UiData::params,
                        p_unit,
                        g_unit,
                        JishynTalkWahSlotParams { bus_idx, slot_idx },
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::FreqShifter {
                    #[derive(Clone, Copy)]
                    struct JishynFreqShifterSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl FreqShifterUnitParams<JishynPluginParams> for JishynFreqShifterSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn coarse<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p1
                        }
                        fn fine<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p2
                        }
                        fn mix<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p3
                        }
                        fn low_xover<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p4
                        }
                        fn high_xover<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p5
                        }
                        fn keytrack<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].freq_shift_keytrack
                        }
                        fn band_enabled<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                            band: usize,
                        ) -> &'a BoolParam {
                            let s = &p.fx_bus_slots(self.bus_idx)[self.slot_idx];
                            match band {
                                0 => &s.freq_shift_low,
                                1 => &s.freq_shift_mid,
                                _ => &s.freq_shift_high,
                            }
                        }
                    }
                    let mod_dests: [ModDestination; 5] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    build_freq_shifter_fx_unit_body(
                        cx,
                        UiData::params,
                        p_unit,
                        g_unit,
                        JishynFreqShifterSlotParams { bus_idx, slot_idx },
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::Diopser {
                    #[derive(Clone, Copy)]
                    struct JishynDiopserSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl DiopserUnitParams<JishynPluginParams> for JishynDiopserSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn stages<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                        ) -> &'a EnumParam<DiopserStagesParam> {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].diopser_stages
                        }
                        fn param<'a>(&self, p: &'a JishynPluginParams, idx: usize) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
                        }
                    }
                    let mod_dests: [ModDestination; 4] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    build_diopser_fx_unit_body(
                        cx,
                        UiData::params,
                        p_unit,
                        g_unit,
                        JishynDiopserSlotParams { bus_idx, slot_idx },
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::Chorus {
                    #[derive(Clone, Copy)]
                    struct JishynChorusSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl ChorusUnitParams<JishynPluginParams> for JishynChorusSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn sync<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].chorus_sync
                        }
                        fn param<'a>(&self, p: &'a JishynPluginParams, idx: usize) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
                        }
                    }
                    let mod_dests: [ModDestination; 8] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let tab_host = Arc::new(JishynSubTabHost {
                        bus_idx,
                        slot_idx,
                        mod_ui: m_unit.clone(),
                    });
                    build_chorus_fx_unit_body(
                        cx,
                        UiData::params,
                        UiData::mod_ui_rev,
                        p_unit,
                        g_unit,
                        JishynChorusSlotParams { bus_idx, slot_idx },
                        tab_host,
                        Some((mod_dests, m_unit, 0)),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::Reverb {
                    #[derive(Clone, Copy)]
                    struct JishynReverbSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl ReverbUnitParams<JishynPluginParams> for JishynReverbSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn freeze<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].reverb_freeze
                        }
                        fn param<'a>(&self, p: &'a JishynPluginParams, idx: usize) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
                        }
                    }
                    struct JishynReverbTabHost {
                        bus_idx: usize,
                        slot_idx: usize,
                        mod_ui: Arc<ModUiState>,
                    }
                    impl ReverbTabHost for JishynReverbTabHost {
                        fn reverb_tab(&self) -> u8 {
                            self.mod_ui.fx_mb_tab(self.bus_idx, self.slot_idx)
                        }
                        fn set_reverb_tab(&self, tab: u8) {
                            self.mod_ui.set_fx_mb_tab(self.bus_idx, self.slot_idx, tab);
                        }
                    }
                    let mod_dests: [ModDestination; 12] = std::array::from_fn(|k| {
                        ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k)
                    });
                    let tab_host = Arc::new(JishynReverbTabHost {
                        bus_idx,
                        slot_idx,
                        mod_ui: m_unit.clone(),
                    });
                    build_reverb_fx_unit_body(
                        cx,
                        UiData::params,
                        UiData::mod_ui_rev,
                        p_unit,
                        g_unit,
                        JishynReverbSlotParams { bus_idx, slot_idx },
                        tab_host,
                        Some((mod_dests, m_unit, 0)),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if matches!(fx_type, FxType::Delay | FxType::Flanger) {
                    #[derive(Clone, Copy)]
                    struct JishynEightKnobSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl EightKnobUnitParams<JishynPluginParams> for JishynEightKnobSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn param<'a>(&self, p: &'a JishynPluginParams, idx: usize) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
                        }
                    }
                    let mod_dests: [ModDestination; 8] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    let tab_host = Arc::new(JishynSubTabHost {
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
                        UiData::params,
                        UiData::mod_ui_rev,
                        p_unit,
                        JishynEightKnobSlotParams { bus_idx, slot_idx },
                        tab_host,
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::Limiter {
                    #[derive(Clone, Copy)]
                    struct JishynLimiterSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl LimiterUnitParams<JishynPluginParams> for JishynLimiterSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn true_peak<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].limiter_true_peak
                        }
                        fn dc_block<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].limiter_dc_block
                        }
                        fn param<'a>(&self, p: &'a JishynPluginParams, idx: usize) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
                        }
                    }
                    let mod_dests: [ModDestination; 8] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    let tab_host = Arc::new(JishynSubTabHost {
                        bus_idx,
                        slot_idx,
                        mod_ui: m_unit.clone(),
                    });
                    build_limiter_fx_unit_body(
                        cx,
                        UiData::params,
                        UiData::mod_ui_rev,
                        p_unit,
                        g_unit,
                        JishynLimiterSlotParams { bus_idx, slot_idx },
                        tab_host,
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::Filter {
                    #[derive(Clone, Copy)]
                    struct JishynFilterSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl FilterUnitParams<JishynPluginParams> for JishynFilterSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn mode<'a>(&self, p: &'a JishynPluginParams) -> &'a EnumParam<FilterModeParam> {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].filter_mode
                        }
                        fn slope<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                        ) -> &'a EnumParam<FxFilterSlopeParam> {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].filter_slope
                        }
                        fn param<'a>(&self, p: &'a JishynPluginParams, idx: usize) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
                        }
                        fn freq2<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p5
                        }
                    }
                    let mod_dests: [ModDestination; 5] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    let filter_drive_db_flag = cx
                        .data::<UiData>()
                        .map(|d| d.filter_drive_db_flag.clone());
                    build_filter_fx_unit_body(
                        cx,
                        UiData::params,
                        p_unit,
                        g_unit,
                        JishynFilterSlotParams { bus_idx, slot_idx },
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                        filter_drive_db_flag,
                    );
                    return;
                }
                if fx_type == FxType::TubeResonator {
                    #[derive(Clone, Copy)]
                    struct JishynTubeResSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl TubeResonatorUnitParams<JishynPluginParams> for JishynTubeResSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn filter_enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].tube_res_filter_enabled
                        }
                        fn dirty_lfo<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].tube_res_dirty_lfo
                        }
                        fn param<'a>(&self, p: &'a JishynPluginParams, idx: usize) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
                        }
                    }
                    let mod_dests: [ModDestination; 8] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    let tab_host = Arc::new(JishynSubTabHost {
                        bus_idx,
                        slot_idx,
                        mod_ui: m_unit.clone(),
                    });
                    build_tube_res_fx_unit_body(
                        cx,
                        UiData::params,
                        UiData::mod_ui_rev,
                        p_unit,
                        g_unit,
                        JishynTubeResSlotParams { bus_idx, slot_idx },
                        tab_host,
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::MultibandDist {
                    #[derive(Clone, Copy)]
                    struct JishynMbDistSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl MultibandDistUnitParams<JishynPluginParams> for JishynMbDistSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn low_xover<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p1
                        }
                        fn high_xover<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p2
                        }
                        fn out_gain<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p3
                        }
                        fn mix<'a>(&self, p: &'a JishynPluginParams) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].p4
                        }
                        fn band_enabled<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                            band: usize,
                        ) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].enabled
                        }
                        fn band_solo<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                            band: usize,
                        ) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].solo
                        }
                        fn band_mode<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                            band: usize,
                        ) -> &'a EnumParam<DistortionModeParam> {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].mode
                        }
                        fn band_drive<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                            band: usize,
                        ) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].drive
                        }
                        fn band_bias<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                            band: usize,
                        ) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].bias
                        }
                        fn band_level<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                            band: usize,
                        ) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].level
                        }
                        fn band_mix<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                            band: usize,
                        ) -> &'a FloatParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].mb_bands[band].mix
                        }
                    }
                    struct JishynMbTabHost {
                        bus_idx: usize,
                        slot_idx: usize,
                        mod_ui: Arc<ModUiState>,
                    }
                    impl MultibandTabHost for JishynMbTabHost {
                        fn mb_tab(&self) -> u8 {
                            self.mod_ui.fx_mb_tab(self.bus_idx, self.slot_idx)
                        }
                        fn set_mb_tab(&self, tab: u8) {
                            self.mod_ui.set_fx_mb_tab(self.bus_idx, self.slot_idx, tab);
                        }
                    }
                    let mod_dests: [ModDestination; 16] =
                        std::array::from_fn(|k| ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k));
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    let tab_host = Arc::new(JishynMbTabHost {
                        bus_idx,
                        slot_idx,
                        mod_ui: m_unit.clone(),
                    });
                    build_multiband_dist_fx_unit_body(
                        cx,
                        UiData::params,
                        UiData::mod_ui_rev,
                        p_unit,
                        g_unit,
                        JishynMbDistSlotParams { bus_idx, slot_idx },
                        tab_host,
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                    return;
                }
                if fx_type == FxType::Convolution {
                    #[derive(Clone, Copy)]
                    struct JishynConvolutionSlotParams {
                        bus_idx: usize,
                        slot_idx: usize,
                    }
                    impl ConvolutionUnitParams<JishynPluginParams> for JishynConvolutionSlotParams {
                        fn enabled<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].enabled
                        }
                        fn reverse<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].conv_reverse
                        }
                        fn normalize<'a>(&self, p: &'a JishynPluginParams) -> &'a BoolParam {
                            &p.fx_bus_slots(self.bus_idx)[self.slot_idx].conv_normalize
                        }
                        fn param<'a>(
                            &self,
                            p: &'a JishynPluginParams,
                            idx: usize,
                        ) -> &'a FloatParam {
                            p.fx_bus_slots(self.bus_idx)[self.slot_idx].param_at(idx)
                        }
                    }
                    struct JishynConvolutionIrHost {
                        bus_idx: usize,
                        slot_idx: usize,
                        params: Arc<JishynPluginParams>,
                        mod_ui: Arc<ModUiState>,
                    }
                    impl ConvolutionIrHost for JishynConvolutionIrHost {
                        fn active_ir_label(&self) -> String {
                            let flat = self.bus_idx * jishyn_dsp::NUM_FX_SLOTS + self.slot_idx;
                            let info = self.mod_ui.conv_bank.ui_info(flat);
                            if info.has_ir {
                                return info.name;
                            }
                            let key = crate::conv_slot_key(self.bus_idx, self.slot_idx);
                            if let Ok(guard) = self.params.fx_conv_ir_paths.lock() {
                                if let Some(path_str) =
                                    guard.get(&key).filter(|s| !s.trim().is_empty())
                                {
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
                            self.mod_ui.conv_bank.ui_info(flat).duration_secs
                        }
                        fn impulse_tree(&self) -> jishyn_ui::controls::DirectoryTree {
                            self.mod_ui.impulses_tree_snapshot()
                        }
                        fn expanded_folder(&self) -> Option<String> {
                            self.mod_ui.expanded_ir_folder_snapshot()
                        }
                        fn open_folder(&self, cx: &mut EventContext, rel_path: &str) {
                            cx.emit(super::super::UiEvent::OpenIrFolder(rel_path.to_string()));
                        }
                        fn toggle_folder(&self, cx: &mut EventContext, rel_path: &str) {
                            cx.emit(super::super::UiEvent::ToggleIrFolder(rel_path.to_string()));
                        }
                        fn clear_ir(&self, cx: &mut EventContext) {
                            cx.emit(super::super::UiEvent::ClearConvIr(
                                self.bus_idx,
                                self.slot_idx,
                            ));
                        }
                        fn browse_ir_file(&self, cx: &mut EventContext) {
                            cx.emit(super::super::UiEvent::BrowseConvIr(
                                self.bus_idx,
                                self.slot_idx,
                            ));
                        }
                        fn select_ir_entry(
                            &self,
                            cx: &mut EventContext,
                            entry: &jishyn_ui::controls::DirectoryFileEntry,
                        ) {
                            cx.emit(super::super::UiEvent::SetConvIr(
                                self.bus_idx,
                                self.slot_idx,
                                entry.path.to_string_lossy().into_owned(),
                            ));
                        }
                        fn step_ir(&self, cx: &mut EventContext, delta: i32) {
                            cx.emit(super::super::UiEvent::StepConvIr(
                                self.bus_idx,
                                self.slot_idx,
                                delta,
                            ));
                        }
                    }

                    let mod_dests: [ModDestination; 8] = std::array::from_fn(|k| {
                        ModDestination::fx_bus_slot_param(bus_idx, slot_idx, k)
                    });
                    let p_scope = p_unit.clone();
                    let m_scope = m_unit.clone();
                    let tab_host = Arc::new(JishynSubTabHost {
                        bus_idx,
                        slot_idx,
                        mod_ui: m_unit.clone(),
                    });
                    let ir_host = Arc::new(JishynConvolutionIrHost {
                        bus_idx,
                        slot_idx,
                        params: p_unit.clone(),
                        mod_ui: m_unit.clone(),
                    });
                    build_convolution_fx_unit_body(
                        cx,
                        UiData::params,
                        UiData::mod_ui_rev,
                        UiData::mod_val_rev,
                        UiData::impulses_dir_rev,
                        p_unit,
                        g_unit,
                        JishynConvolutionSlotParams { bus_idx, slot_idx },
                        tab_host,
                        ir_host,
                        Some((mod_dests, m_unit, 0)),
                        move || slot_scope_snapshot(bus_idx, slot_idx, &p_scope, &m_scope),
                        tokens::KNOB_FX_UNIT_2X2,
                    );
                }
}
