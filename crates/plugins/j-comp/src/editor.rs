use super::JCompParams;
use jishyn_dsp::{CurveBandTelemetry, TransferCurve};
use jishyn_ui::{
    fx_units::{comp::*, *},
    tokens::*,
    widgets::LedToggleSwitch,
};
use nih_plug::prelude::*;
use nih_plug_vizia::vizia::prelude::*;
use std::sync::Arc;
type ModelData = StandaloneFxUiData<JCompParams>;

#[derive(Clone, Copy)]
struct Standalone;
impl CompUnitParams<JCompParams> for Standalone {
    fn lens() -> impl Lens<Target = Arc<JCompParams>> + Clone {
        ModelData::params
    }
    fn controls(self, p: &JCompParams) -> CompControls<'_> {
        CompControls {
            enabled: &p.en,
            mode: &p.mode,
            polarity: &p.pol,
            dc: &p.dc,
            filter: &p.sc_flt,
            external: Some((&p.ext_sc, &p.sc_listen)),
            values: p.values(),
        }
    }
    fn curve(self, p: &JCompParams) -> TransferCurve {
        p.curve.current.load().curve
    }
    fn write(self, p: &JCompParams, curve: TransferCurve) {
        p.curve.publish(curve)
    }
}

pub fn create(
    params: Arc<JCompParams>,
    meters: Arc<CurveBandTelemetry>,
) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(params.editor_state.clone(), move |cx, gui, theme, scale| {
        let panel = Arc::new(CompPanel {
            params: params.clone(),
            gui,
            adapter: Standalone,
            meters: meters.clone(),
            targets: None,
        });
        build_expanded_standalone_shell(
            cx,
            ExpandedStandaloneHeaderSpec {
                header_title: "J-COMP",
                width: COMP_WINDOW_W,
                height: COMP_WINDOW_H,
            },
            params.clone(),
            theme,
            scale,
            true,
            |cx| {
                LedToggleSwitch::new(cx, ModelData::params, |p| &p.en, "", "")
                    .width(Pixels(FX_UNIT_LED_W))
                    .height(Pixels(FX_UNIT_ARROW_H))
                    .top(Stretch(1.))
                    .bottom(Stretch(1.));
            },
            move |cx| build_comp_workstation_body(cx, &panel),
        );
    })
}
