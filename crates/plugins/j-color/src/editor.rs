use crate::{JColorParams, presets};
use jishyn_dsp::ColorTelemetry;
use jishyn_ui::{
    fx_units::{color::*, color_scales::Notes, *},
    tokens::*,
};
use nih_plug::prelude::*;
use nih_plug_vizia::vizia::prelude::*;
use std::sync::Arc;
type DataModel = StandaloneFxUiData<JColorParams>;
#[derive(Clone, Copy)]
struct Standalone;
impl ColorUnitParams<JColorParams> for Standalone {
    fn lens() -> impl Lens<Target = Arc<JColorParams>> + Clone {
        DataModel::params
    }
    fn revision() -> impl Lens<Target = u64> + Clone {
        DataModel::val_rev
    }
    fn controls(self, p: &JColorParams) -> ColorControls<'_> {
        ColorControls {
            enabled: &p.enabled,
            formant_snap: &p.formant_snap,
            gate_mute: &p.gate_mute,
            resolution: &p.resolution,
            mode: &p.mode,
            midi_mode: &p.midi_mode,
            root_key: &p.root_key,
            values: [
                &p.pull,
                &p.snap,
                &p.thresh,
                &p.mix,
                &p.focus,
                &p.glide,
                &p.bloom,
                &p.tilt,
                &p.formant,
                &p.shift,
                &p.lo_split,
                &p.hi_split,
                &p.out_gain,
            ],
        }
    }
    fn notes(self, p: &JColorParams) -> Notes {
        p.notes().map(|n| n.value())
    }
    fn write(self, p: &JColorParams, setter: &ParamSetter, states: Notes) {
        for (n, v) in p.notes().into_iter().zip(states) {
            if n.value() != v {
                setter.begin_set_parameter(n);
                setter.set_parameter(n, v);
                setter.end_set_parameter(n);
            }
        }
    }
    fn scale_trigger(self, cx: &mut Context, p: Arc<JColorParams>) {
        presets::scale_trigger(cx, p)
    }
    fn save_scale(self, cx: &mut EventContext, _: Notes) {
        presets::open_scale(cx)
    }
}
pub fn create(params: Arc<JColorParams>, meters: Arc<ColorTelemetry>) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(params.editor_state.clone(), move |cx, gui, theme, scale| {
        presets::install(cx, params.clone(), gui.clone());
        let panel = ColorPanel::new(params.clone(), gui, Standalone, meters.clone(), None);
        let header = panel.clone();
        let header_params = params.clone();
        build_expanded_standalone_shell(
            cx,
            ExpandedStandaloneHeaderSpec {
                header_title: "J-COLOR",
                width: COLOR_WINDOW_W,
                height: COLOR_WINDOW_H,
            },
            params.clone(),
            theme,
            scale,
            true,
            move |cx| {
                presets::header(cx, header_params.clone());
                build_color_header(cx, &header);
            },
            move |cx| build_color_workstation_body(cx, &panel),
        );
        presets::overlay(cx);
    })
}
