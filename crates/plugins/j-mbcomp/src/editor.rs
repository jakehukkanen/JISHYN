use super::JMbCompParams;
use jishyn_dsp::{MbBandSettings, MbCompTelemetry};
use jishyn_ui::{
    fx_units::{multiband_comp::*, params::*, *},
    tokens::*,
    widgets::LedToggleSwitch,
};
use nih_plug::prelude::*;
use nih_plug_vizia::vizia::prelude::*;
use std::sync::Arc;
type ModelData = StandaloneFxUiData<JMbCompParams>;

#[derive(Clone, Copy)]
struct Standalone;
impl MbCompUnitParams<JMbCompParams> for Standalone {
    fn lens() -> impl Lens<Target = Arc<JMbCompParams>> + Clone {
        ModelData::params
    }
    fn count(self, p: &JMbCompParams) -> &EnumParam<MbBandCountParam> {
        &p.band_count
    }
    fn external(self, p: &JMbCompParams) -> Option<[&BoolParam; 2]> {
        Some([&p.ext_sc, &p.sc_listen])
    }
    fn global(self, p: &JMbCompParams, k: usize) -> &FloatParam {
        [&p.xov1, &p.xov2, &p.xov3, &p.mix, &p.out_gain][k]
    }
    fn knob(self, p: &JMbCompParams, i: usize, k: usize) -> Option<&FloatParam> {
        Some(p.bands()[i].values()[k])
    }
    fn band(self, p: &JMbCompParams, i: usize) -> MbBandSettings {
        p.bands()[i].settings(p.curves.current.load().curve[i])
    }
    fn write(self, p: &JMbCompParams, i: usize, b: MbBandSettings, gui: &dyn GuiContext) {
        let setter = ParamSetter::new(gui);
        let band = p.bands()[i];
        fn set<T: Param>(setter: &ParamSetter, param: &T, value: T::Plain)
        where
            T::Plain: PartialEq,
        {
            if param.unmodulated_plain_value() != value {
                setter.begin_set_parameter(param);
                setter.set_parameter(param, value);
                setter.end_set_parameter(param);
            }
        }
        set(&setter, &band.en, b.enabled);
        set(&setter, &band.solo, b.solo);
        set(&setter, &band.mute, b.mute);
        set(&setter, &band.dc, b.dc);
        set(
            &setter,
            &band.mode,
            CurveDynamicsModeParam::from_index(b.mode as usize),
        );
        set(
            &setter,
            &band.pol,
            CurvePolarityModeParam::from_index(b.polarity as usize),
        );
        set(
            &setter,
            &band.sc_flt,
            DetectorFilterModeParam::from_index(b.filter as usize),
        );
        let mut curves = p.curves.current.load().curve;
        if curves[i] != b.curve {
            curves[i] = b.curve;
            p.curves.publish(curves);
        }
    }
}

pub fn create(params: Arc<JMbCompParams>, meters: Arc<MbCompTelemetry>) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(params.editor_state.clone(), move |cx, gui, theme, scale| {
        let panel = Arc::new(MbCompPanel {
            params: params.clone(),
            gui,
            adapter: Standalone,
            meters: meters.clone(),
            tabs: None,
            targets: None,
        });
        build_expanded_standalone_shell(
            cx,
            ExpandedStandaloneHeaderSpec {
                header_title: "J-MBCOMP",
                width: MBCOMP_WINDOW_W,
                height: MBCOMP_WINDOW_H,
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
            move |cx| build_mb_comp_workstation_body(cx, &panel),
        );
    })
}
