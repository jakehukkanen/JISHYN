//! Central visual and layout design tokens for `JISHYN` and standalone FX plugins.

use jishyn_dsp::fx::FxType;

pub const WINDOW_W: u32 = 1568;
pub const WINDOW_H: u32 = 882;
pub const HEADER_H: f32 = 46.0;

pub const LEFT_WING_W: f32 = 352.0;
pub const RIGHT_WING_W: f32 = 642.0;

pub const SPACE_XS: f32 = 2.0;
pub const SPACE_SM: f32 = 4.0;
pub const SPACE_MD: f32 = 6.0;
pub const SPACE_LG: f32 = 8.0;

pub const CARD_PAD: f32 = 6.0;
pub const MODSEQ_TITLE_W: f32 = 60.0;
pub const MODSEQ_MODE_STRIP_W: f32 = 148.0;
pub const MODSEQ_PRESET_BUTTON_W: f32 = 40.0;
pub const HEADER_STRIP_H: f32 = 20.0;
pub const PILL_H: f32 = 18.0;
pub const CONTROL_H: f32 = 20.0;
pub const COMP_WINDOW_W: u32 = 760;
pub const COMP_WINDOW_H: u32 = 480;
pub const COMP_POPOUT_W: u32 = 720;
pub const COMP_POPOUT_H: u32 = 460;
pub const MBCOMP_WINDOW_W: u32 = 900;
pub const MBCOMP_WINDOW_H: u32 = 580;
pub const MBCOMP_POPOUT_W: u32 = 860;
pub const MBCOMP_POPOUT_H: u32 = 540;
pub const CURVE_EDITOR_TOOLBAR_H: f32 = CONTROL_H;
pub const CURVE_PREVIEW_H: f32 = 72.0;
pub const DYNAMICS_HISTORY_H: f32 = 96.0;
pub const FX_UNIT_INV_W: f32 = 52.0;
pub const STEP_BTN_W: f32 = 16.0;
pub const READOUT_H: f32 = 17.0;
pub const RADIUS_PILL: f32 = 3.0;

pub const KNOB_OSC: f32 = 30.0;
pub const KNOB_FLT: f32 = 42.0;
pub const KNOB_STD: f32 = 28.0;
pub const KNOB_FX_UNIT_2X2: f32 = 46.0;
pub const KNOB_COMPACT: f32 = 24.0;
pub const KNOB_HEADER: f32 = 36.0;

pub const KNOB_TITLE_H: f32 = 15.0;
pub const KNOB_TITLE_COMPACT_H: f32 = 14.0;
pub const KNOB_READOUT_H: f32 = 14.0;
pub const TOOLTIP_H: f32 = 20.0;
pub const TOOLTIP_WRAP_W: f32 = 220.0;

// Left Wing: Oscillators, Noise & Inserts
pub const OSC_LED_W: f32 = 52.0;
pub const OSC_SCOPE_W: f32 = 92.0;
pub const LEFT_DOCK_H: f32 = MACROS_DOCK_H;
pub const DOCK_LED_W: f32 = 46.0;
pub const KNOB_SOURCE: f32 = 38.0;
pub const KNOB_PANEL: f32 = 40.0;
pub const CENTER_TABS_H: f32 = 72.0;
pub const CENTER_TAB_H: f32 = 22.0;
pub const HEADER_VOICING_W: f32 = 296.0;
pub const HEADER_SCOPE_W: f32 = 56.0;
pub const HEADER_SCOPE_H: f32 = 34.0;
pub const ROUTING_GROUP_W: f32 = 190.0;
pub const DIVIDER_H: f32 = 1.0;

// Center Wing: Filters, Voice & Macros
pub const FILTER_SECTION_H: f32 = 236.0;
pub const FILTER_LED_W: f32 = 62.0;
pub const FILTER_SLOPE_W: f32 = 60.0;
pub const FILTER_SCOPE_H: f32 = 72.0;
pub const VOICE_COL_MODE_W: f32 = 72.0;
pub const VOICE_COL_MPE_W: f32 = 68.0;
pub const VOICE_FLT_KT_CELL_W: f32 = 58.0;
pub const VOICE_FLT_KT_STRIP_CELL_W: f32 = 80.0;
pub const VOICE_FLT_KT_GAP: f32 = 36.0;
pub const MODSEQ_ROW_SEP_H: f32 = 4.0;
pub const MODSEQ_BOTTOM_BAR_H: f32 = 144.0;
pub const MODSEQ_LFO_BOTTOM_BAR_H: f32 = 112.0;
pub const MODSEQ_PALETTE_W: f32 = 236.0;
pub const MODSEQ_DROPDOWN_W: f32 = 78.0;
pub const MACROS_DOCK_H: f32 = 134.0;
pub const PERF_PILL_COL_W: f32 = 44.0;
pub const MACRO_PILL_W: f32 = 28.0;
pub const MACRO_HDR_H: f32 = 15.0;

// Right Wing: 3-Lane Scrollable FX Rack & Variable-Height FX Units
pub const FX_UNIT_W: f32 = 200.0;
pub const FX_LANE_HEADER_H: f32 = 58.0;
pub const FX_LANE_ROUTE_COL_W: f32 = 90.0;
pub const FX_LANE_KNOBS_W: f32 = 92.0;
pub const FX_LANE_SCROLL_GUTTER: f32 = 10.0;
pub const FX_LANE_LED_SIZE: f32 = 14.0;
pub const FX_LANE_HEADER_GAP: f32 = 3.0;
pub const FX_MENU_RULE_H: f32 = 1.0;
pub const FX_LANE_MUTE_W: f32 = 16.0;
pub const FX_LANE_MUTE_H: f32 = 15.0;
pub const FX_UNIT_HEADER_H: f32 = 20.0;
pub const FX_UNIT_LED_W: f32 = 18.0;
pub const FX_UNIT_STACK_W: f32 = 38.0;
pub const FX_UNIT_ARROW_W: f32 = 13.0;
pub const FX_UNIT_ARROW_H: f32 = 18.0;
pub const FX_UNIT_COLLAPSE_W: f32 = 16.0;
pub const FX_UNIT_EMPTY_SLOT_H: f32 = 160.0;
pub const FX_UNIT_TRAILING_SLOT_H: f32 = 112.0;
pub const FX_UNIT_SEAM_H: f32 = 6.0;
pub const FX_UNIT_DRAG_REMOVE_MARGIN: f32 = 28.0;
pub const FX_PICKER_W: f32 = 276.0;
pub const FX_CTX_MENU_W: f32 = 182.0;
pub const FX_UNIT_SCOPE_H: f32 = 64.0;
pub const FX_UNIT_SCOPE_TALL_H: f32 = 80.0;
pub const FX_UNIT_KNOB_ROW_H: f32 = 40.0;
pub const FX_UNIT_KNOB_ROW_2X2_H: f32 = 64.0;
pub const FX_UNIT_2X2_INSET_X: f32 = 27.0;
pub const FX_UNIT_2X2_TOP_PAD: f32 = 10.0;
pub const FX_UNIT_2X2_BOTTOM_PAD: f32 = 6.0;

// Standalone single-FX plugin shell metrics (built around FX_UNIT_W)
pub const MBDIST_WINDOW_W: u32 = 720;
pub const MBDIST_WINDOW_H: u32 = 520;
pub const MBDIST_SCOPE_H: f32 = 110.0;
pub const MBDIST_SCOPE_CARD_H: f32 = 2.0 * CARD_PAD + CONTROL_H + SPACE_MD + MBDIST_SCOPE_H;
pub const MBDIST_BAND_H: f32 = 206.0;
pub const MBDIST_MASTER_H: f32 = 92.0;
pub const MBDIST_READOUT_W: f32 = 196.0;
pub const MBDIST_MODE_W: f32 = 168.0;
pub const MBDIST_SOLO_W: f32 = 24.0;
pub const MBDIST_BANK_TITLE_H: f32 = 14.0;
pub const MBDIST_DIVIDER_W: f32 = 1.0;

pub const EQ_WINDOW_W: u32 = 880;
pub const EQ_WINDOW_H: u32 = 540;
pub const EQ_DRAWER_W: f32 = 240.;
pub const EQ_FOOTER_H: f32 = 74.;
pub const EQ_STATUS_H: f32 = 24.;
pub const EQ_KNOB: f32 = 34.;
pub const EQ_GLOBAL_KNOB: f32 = 38.;
pub const EQ_ROW_H: f32 = 52.;
pub const COLOR_WINDOW_W: u32 = 480;
pub const COLOR_WINDOW_H: u32 = 532;
pub const COLOR_SPECTRUM_CARD_H: f32 = 186.;
pub const COLOR_KEYBOARD_CARD_H: f32 = 146.;
pub const COLOR_DECK_CARD_H: f32 = 126.;
pub const COLOR_KNOB: f32 = 42.;

pub const HENSHYN_WINDOW_W: u32 = 720;
pub const HENSHYN_WINDOW_H: u32 = 452;
pub const HENSHYN_KNOB: f32 = 38.0;
pub const EXPANDED_SETTINGS_CARD_W: f32 = 260.0;
pub const STANDALONE_FX_PAD: f32 = 12.0;
pub const STANDALONE_FX_HEADER_H: f32 = 34.0;

/// Variable scope height per effect unit so collapsed/simple/dense FX size proportionally inside scrollable lanes.
#[inline]
pub const fn fx_unit_scope_height(fx_type: FxType) -> f32 {
    match fx_type {
        FxType::Off | FxType::Utility | FxType::Chorus | FxType::Delay | FxType::Reverb => 0.0,
        FxType::JSatClipper
        | FxType::Limiter
        | FxType::Filter
        | FxType::MultibandDist
        | FxType::Distortion
        | FxType::TubeResonator
        | FxType::Diopser
        | FxType::Comp
        | FxType::MultibandComp
        | FxType::ParametricEq
        | FxType::Color
        | FxType::TalkWah
        | FxType::FreqShifter
        | FxType::Convolution => FX_UNIT_SCOPE_TALL_H,
        FxType::Ott | FxType::Flanger | FxType::Phaser => FX_UNIT_SCOPE_H,
    }
}

/// Card width for standalone single-FX plugins (`200 px` for all active units).
#[inline]
pub const fn standalone_fx_card_width(_fx_type: FxType) -> f32 {
    FX_UNIT_W
}

/// Computes the deterministic logical window `(width, height)` for a standalone single-FX plugin.
#[inline]
pub const fn standalone_fx_window_size(fx_type: FxType) -> (u32, u32) {
    let scope_h = fx_unit_scope_height(fx_type) as u32;
    let w = (standalone_fx_card_width(fx_type) + STANDALONE_FX_PAD * 2.0) as u32;
    let grid_2x2_delta =
        (FX_UNIT_KNOB_ROW_2X2_H * 2.0 + SPACE_MD + FX_UNIT_2X2_TOP_PAD + FX_UNIT_2X2_BOTTOM_PAD
            - FX_UNIT_KNOB_ROW_H) as u32;
    let extra_h = match fx_type {
        FxType::MultibandComp => return (MBCOMP_WINDOW_W, MBCOMP_WINDOW_H),
        FxType::Comp => return (COMP_WINDOW_W, COMP_WINDOW_H),
        FxType::ParametricEq => return (EQ_WINDOW_W, EQ_WINDOW_H),
        FxType::Color => return (COLOR_WINDOW_W, COLOR_WINDOW_H),
        // 4-knob 2x2 or 5-knob 3-over-2 grid + 20 px context/toggle strip (20 + 4 + 110 = 134)
        FxType::Utility
        | FxType::JSatClipper
        | FxType::Distortion
        | FxType::Diopser
        | FxType::Filter
        | FxType::TalkWah
        | FxType::FreqShifter => ((CONTROL_H + SPACE_SM) as u32) + grid_2x2_delta,
        // 2-tab 2x2 / 2-over-3 grid + 18 px tab bar (18 + 4 + 110 = 132)
        FxType::Ott | FxType::Flanger | FxType::Delay => ((PILL_H + SPACE_SM) as u32) + grid_2x2_delta,
        // 12-knob 3-tab 2x2 grid + 18 px tab bar + 20 px FREEZE strip
        FxType::Reverb
        // 8-knob 2-tab 2x2 grid + 18 px tab bar + 20 px context/toggle strip
        | FxType::Chorus
        | FxType::Limiter
        | FxType::TubeResonator
        | FxType::Phaser => {
            ((PILL_H + SPACE_SM) as u32) + ((CONTROL_H + SPACE_SM) as u32) + grid_2x2_delta
        }
        // 8-knob 2-tab 2x2 grid + IR selector strip + REV/NORM toggle strip + 18 px tab bar
        FxType::Convolution => {
            ((CONTROL_H + SPACE_SM) as u32) * 2 + ((PILL_H + SPACE_SM) as u32) + grid_2x2_delta
        }
        // 5-tab 2x2 / 3-over-2 grid + all-bands algo dropdown + [L][S][M][S][H][S] strip + tab bar + context strip
        FxType::MultibandDist => {
            ((CONTROL_H + SPACE_SM) as u32) * 3 + ((PILL_H + SPACE_SM) as u32) + grid_2x2_delta
        }
        FxType::Off => 0,
    };
    let scope_gap = if scope_h > 0 { SPACE_SM as u32 } else { 0 };
    // Header bar (34) + chassis top/bottom padding (20) + card padding (12) + card header (20)
    // + scope (if any) + body gaps + knob row (40) + extra_h + bottom margin
    let h = (STANDALONE_FX_HEADER_H as u32)
        + 20
        + (CARD_PAD as u32 * 2)
        + (FX_UNIT_HEADER_H as u32)
        + (SPACE_SM as u32)
        + scope_gap
        + scope_h
        + (FX_UNIT_KNOB_ROW_H as u32)
        + extra_h
        + 4;
    (w, h)
}

pub const SHYNKICK_WINDOW_W: u32 = 1040;
pub const SHYNKICK_WINDOW_H: u32 = 728;
pub const SHYNKICK_FX_WING_W: f32 = 228.0;
pub const SHYNKICK_MSEG_H: f32 = 280.0;
pub const SHYNKICK_SOURCE_STRIP_H: f32 = 186.0;
pub const SHYNKICK_VALUE_W: f32 = 88.0;

pub const METER_WINDOW_W: u32 = 940;
pub const METER_WINDOW_H: u32 = 600;
pub const METER_RIGHT_COL_W: f32 = 270.;
pub const METER_SPEC_CARD_H: f32 = 364.;
pub const METER_VECTORSCOPE_CARD_H: f32 = 226.;
pub const METER_CORR_BAR_H: f32 = 14.;
pub const METER_LOUDNESS_BARS_W: f32 = 74.;
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mbdist_workstation_fits_chassis() {
        assert_eq!((MBDIST_WINDOW_W, MBDIST_WINDOW_H), (720, 520));
        assert_eq!(
            STANDALONE_FX_HEADER_H
                + 2.0 * STANDALONE_FX_PAD
                + MBDIST_SCOPE_CARD_H
                + MBDIST_BAND_H
                + MBDIST_MASTER_H
                + 2.0 * SPACE_LG,
            MBDIST_WINDOW_H as f32
        );
        assert_eq!(
            MBDIST_WINDOW_W as f32 - 2.0 * (STANDALONE_FX_PAD + SPACE_MD),
            3.0 * 228.0
        );
    }

    #[test]
    fn standalone_fx_window_sizes_match_spec() {
        assert_eq!(standalone_fx_window_size(FxType::MultibandComp), (900, 580));
        assert_eq!(standalone_fx_window_size(FxType::Comp), (760, 480));
        assert_eq!(fx_unit_scope_height(FxType::Comp), 80.);
        assert_eq!(standalone_fx_window_size(FxType::Ott), (224, 334));
        assert_eq!(standalone_fx_window_size(FxType::Convolution), (224, 398));
        assert_eq!(standalone_fx_window_size(FxType::JSatClipper), (224, 352));
        assert_eq!(standalone_fx_window_size(FxType::Limiter), (224, 374));
        assert_eq!(standalone_fx_window_size(FxType::TubeResonator), (224, 374));
        assert_eq!(standalone_fx_window_size(FxType::MultibandDist), (224, 422));
        assert_eq!(standalone_fx_window_size(FxType::TalkWah), (224, 352));
        assert_eq!(standalone_fx_window_size(FxType::FreqShifter), (224, 352));
    }

    #[test]
    fn j_color_workstation_fits_chassis() {
        assert_eq!((COLOR_WINDOW_W, COLOR_WINDOW_H), (480, 532));
        assert_eq!(
            COLOR_KEYBOARD_CARD_H,
            2. * CARD_PAD + 2. * SPACE_SM + CONTROL_H + 88. + PILL_H
        );
        assert_eq!(
            COLOR_SPECTRUM_CARD_H,
            2. * CARD_PAD + 2. * SPACE_MD + 126. + 2. * PILL_H
        );
        assert_eq!(
            STANDALONE_FX_HEADER_H
                + 2. * STANDALONE_FX_PAD
                + COLOR_SPECTRUM_CARD_H
                + 2. * SPACE_LG
                + COLOR_KEYBOARD_CARD_H
                + COLOR_DECK_CARD_H,
            COLOR_WINDOW_H as f32
        );
    }

    #[test]
    fn eq_chassis_fit() {
        assert_eq!(FX_UNIT_W, 200.);
        assert_eq!(fx_unit_scope_height(FxType::ParametricEq), 80.);
        assert_eq!(standalone_fx_window_size(FxType::ParametricEq), (880, 540));
        let w = EQ_WINDOW_W as f32 - 2. * STANDALONE_FX_PAD;
        let h = EQ_WINDOW_H as f32 - 2. * STANDALONE_FX_PAD - STANDALONE_FX_HEADER_H;
        assert_eq!((w, h), (856., 482.));
        assert_eq!(w - EQ_DRAWER_W - SPACE_MD, 610.);
        assert_eq!(h - EQ_FOOTER_H - EQ_STATUS_H - 2. * SPACE_MD, 372.);
        assert!(std::hint::black_box(EQ_ROW_H) >= KNOB_TITLE_H + SPACE_XS + EQ_KNOB);
    }
}
