use crate::JEqParams;
use jishyn_dsp::EqTelemetry;
use jishyn_ui::{fx_units::*, tokens::*};
use nih_plug::prelude::*;
use nih_plug_vizia::vizia::prelude::*;
use std::sync::Arc;

impl ParametricEqUnitParams for JEqParams {
    fn lens() -> impl Lens<Target = Arc<Self>> + Clone {
        StandaloneFxUiData::<Self>::params
    }
    fn band(&self, i: usize) -> Option<EqBandControls<'_>> {
        let b = &self.bands[i];
        Some(EqBandControls {
            used: &b.used,
            enabled: &b.enabled,
            solo: &b.solo,
            shape: &b.shape,
            slope: &b.slope,
            placement: &b.placement,
            values: [&b.freq, &b.gain, &b.q],
        })
    }
    fn global(&self) -> Option<EqGlobalControls<'_>> {
        Some(EqGlobalControls {
            enabled: &self.enabled,
            phase: &self.phase_mode,
            range: &self.range,
            tilt: &self.tilt,
            values: [&self.scale, &self.out_gain, &self.mix],
        })
    }
}

pub fn create(params: Arc<JEqParams>, meters: Arc<EqTelemetry>) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(params.editor_state.clone(), move |cx, gui, theme, scale| {
        let panel = ParametricEqPanel::new(cx, params.clone(), gui, meters.clone());
        let header = panel.clone();
        standalone_shell::build_workstation_shell(
            cx,
            ExpandedStandaloneHeaderSpec {
                header_title: "J-EQ",
                width: EQ_WINDOW_W,
                height: EQ_WINDOW_H,
            },
            params.clone(),
            theme,
            scale,
            true,
            |cx| {
                jishyn_ui::widgets::LedToggleSwitch::with_polarity(
                    cx,
                    JEqParams::lens(),
                    |p| &p.enabled,
                    "BYPASS",
                    "BYPASS",
                    true,
                )
                .width(Pixels(76.))
                .height(Pixels(CONTROL_H))
                .top(Stretch(1.))
                .bottom(Stretch(1.));
            },
            move |cx| header.header(cx),
            move |cx| panel.body(cx),
        );
    })
}
