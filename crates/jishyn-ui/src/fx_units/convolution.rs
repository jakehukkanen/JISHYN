//! Shared `200 px` variable-height FX Unit view for `Convolution`:
//! - `80 px` IR waveform + `DECAY` / `PRE-DLY` envelope scope (zero on-scope controls)
//! - `20 px` IR selector strip: `[<] [Cascading DirectoryTree Dropdown] [>]`
//! - `20 px` utility strip: `[REV]` `[NORM]` `[IR length readout]`
//! - `18 px` `MAIN | EQ` tab bar
//! - Equidistant `2×2` `46 px` knob grid (`MAIN`: `SIZE`, `DECAY`, `PRE-DLY`, `MIX`;
//!   `EQ`: `LOW CUT`, `HIGH CUT`, `WIDTH`, `IR GAIN`).

use std::sync::Arc;

use jishyn_dsp::FxType;
use jishyn_dsp::mod_matrix::ModDestination;
use nih_plug::prelude::{BoolParam, FloatParam, GuiContext, ParamSetter};
use nih_plug_vizia::vizia::prelude::*;

use crate::controls::{
    ArrowButton, ArrowDir, DirectoryFileEntry, DirectoryTree, ScrollDropdown, bold_label,
    build_directory_tree_panes, build_dropdown_trigger_labels,
};
use crate::scopes::{FxSlotScopeSnapshot, FxSlotVisualizer};
use crate::shell::{ModUiHost, UiKitEvent};
use crate::tokens;

use super::formatters::format_reverb_decay_secs;
use super::simple_units::{FxSubTabHost, build_2x2_knob_grid};

/// Parameter projection trait for the shared `Convolution` FX Unit view.
/// Implemented by both standalone `j-convolution` and `JISHYN`'s `(bus_idx, slot_idx)` rack slots.
pub trait ConvolutionUnitParams<Params: 'static>: Copy + Send + Sync + 'static {
    fn enabled<'a>(&self, p: &'a Params) -> &'a BoolParam;
    fn reverse<'a>(&self, p: &'a Params) -> &'a BoolParam;
    fn normalize<'a>(&self, p: &'a Params) -> &'a BoolParam;
    /// `idx` in `0..4` = `MAIN` (`SIZE`, `DECAY`, `PRE-DLY`, `MIX`),
    /// `4..8` = `EQ` (`LOW CUT`, `HIGH CUT`, `WIDTH`, `IR GAIN`).
    fn param<'a>(&self, p: &'a Params, idx: usize) -> &'a FloatParam;
}

/// Host abstraction for IR browsing, stepping, file-picking, and status readout.
pub trait ConvolutionIrHost: Send + Sync + 'static {
    /// Display name of the currently selected IR (e.g. `"ConcertHall"` or `"<None>"`).
    fn active_ir_label(&self) -> String;
    /// Prepared IR duration in seconds (`0.0` when no IR is loaded).
    fn active_ir_duration_secs(&self) -> f32;
    /// Current recursive `DirectoryTree` scanned from `impulses_dir`.
    fn impulse_tree(&self) -> DirectoryTree;
    /// Currently expanded folder relative path inside the cascading IR dropdown.
    fn expanded_folder(&self) -> Option<String>;
    fn open_folder(&self, cx: &mut EventContext, rel_path: &str);
    fn toggle_folder(&self, cx: &mut EventContext, rel_path: &str);
    /// Clears the loaded IR back to `<None>`.
    fn clear_ir(&self, cx: &mut EventContext);
    /// Opens an OS `.wav` file dialog to load any single IR file.
    fn browse_ir_file(&self, cx: &mut EventContext);
    /// Loads a specific `.wav` IR selected from the `DirectoryTree`.
    fn select_ir_entry(&self, cx: &mut EventContext, entry: &DirectoryFileEntry);
    /// Steps to the previous (`delta < 0`) or next (`delta > 0`) IR in the scanned tree.
    fn step_ir(&self, cx: &mut EventContext, delta: i32);
}

/// Shared `Convolution` FX Unit body (`80 px` scope + `20 px` IR strip + `20 px` toggle strip +
/// `18 px` `MAIN | EQ` tab bar + equidistant `2×2` knob grid).
#[allow(clippy::too_many_arguments)]
pub fn build_convolution_fx_unit_body<L, R, V, D, Params, U, FScope>(
    cx: &mut Context,
    params_lens: L,
    ui_rev_lens: R,
    val_rev_lens: V,
    dir_rev_lens: D,
    params: Arc<Params>,
    gui_context: Arc<dyn GuiContext>,
    unit_params: U,
    tab_host: Arc<dyn FxSubTabHost>,
    ir_host: Arc<dyn ConvolutionIrHost>,
    mod_targets: Option<([ModDestination; 8], Arc<dyn ModUiHost>, u8)>,
    scope_provider: FScope,
    knob_sz: f32,
) where
    L: Lens<Target = Arc<Params>> + Clone,
    R: Lens<Target = u64> + Clone,
    V: Lens<Target = u64> + Clone,
    D: Lens<Target = u64> + Clone,
    Params: Send + Sync + 'static,
    U: ConvolutionUnitParams<Params>,
    FScope: Fn() -> FxSlotScopeSnapshot + Send + Sync + 'static,
{
    let scope_h = tokens::fx_unit_scope_height(FxType::Convolution);
    let main_defs = jishyn_dsp::FxSlotParams::default_params_for_type(FxType::Convolution);
    let eq_defs = jishyn_dsp::FxSlotParams::default_eq_params_for_type(FxType::Convolution);

    let ir_strip_host = ir_host.clone();
    let ir_strip_val_rev = val_rev_lens.clone();
    let ir_strip_dir = dir_rev_lens;

    let toggle_ir_host = ir_host;
    let toggle_val_rev = val_rev_lens;
    let toggle_params = params.clone();
    let toggle_gui = gui_context;
    let toggle_lens = params_lens.clone();

    let tab_rev = ui_rev_lens.clone();
    let tab_h = tab_host.clone();
    let grid_rev = ui_rev_lens;
    let grid_h = tab_host;

    VStack::new(cx, move |cx| {
        // 1. 80 px IR waveform + DECAY / PRE-DLY envelope scope (zero on-scope controls)
        FxSlotVisualizer::new(cx, scope_provider)
            .hoverable(false)
            .width(Stretch(1.0))
            .height(Pixels(scope_h));

        // 2. 20 px IR Selector Strip: [<] [Cascading DirectoryTree Dropdown] [>]
        HStack::new(cx, move |cx| {
            let h_prev = ir_strip_host.clone();
            ArrowButton::new(cx, move |cx| h_prev.step_ir(cx, -1), ArrowDir::Left)
                .width(Pixels(tokens::FX_UNIT_ARROW_W))
                .height(Pixels(tokens::FX_UNIT_ARROW_H))
                .top(Stretch(1.0))
                .bottom(Stretch(1.0));

            let h_step = ir_strip_host.clone();
            let h_trig = ir_strip_host.clone();
            let h_pop = ir_strip_host.clone();
            let rev_trig = ir_strip_val_rev.clone();
            let dir_pop = ir_strip_dir.clone();
            ScrollDropdown::new(
                cx,
                move |cx, delta| h_step.step_ir(cx, delta as i32),
                move |cx| {
                    Dropdown::new(
                        cx,
                        move |cx| {
                            let h = h_trig.clone();
                            let text_lens = rev_trig.clone().map(move |_| h.active_ir_label());
                            HStack::new(cx, move |cx| {
                                build_dropdown_trigger_labels(cx, text_lens);
                            })
                            .width(Stretch(1.0))
                            .height(Stretch(1.0))
                            .child_top(Pixels(0.0))
                            .child_bottom(Pixels(0.0))
                            .overflow(Overflow::Hidden)
                        },
                        move |cx| {
                            let h_bind = h_pop.clone();
                            Binding::new(cx, dir_pop.clone(), move |cx, _| {
                                let tree = h_bind.impulse_tree();
                                let expanded = h_bind.expanded_folder();
                                let h_hdr = h_bind.clone();
                                let h_open = h_bind.clone();
                                let h_toggle = h_bind.clone();
                                let h_sel = h_bind.clone();
                                build_directory_tree_panes(
                                    cx,
                                    tree,
                                    expanded,
                                    move |cx| {
                                        let h_clr = h_hdr.clone();
                                        bold_label(cx, "<None>", "dropdown-item").on_press(
                                            move |cx| {
                                                h_clr.clear_ir(cx);
                                                cx.emit(PopupEvent::Close);
                                            },
                                        );
                                        let h_br = h_hdr.clone();
                                        bold_label(cx, "Load IR...", "dropdown-item").on_press(
                                            move |cx| {
                                                cx.emit(PopupEvent::Close);
                                                h_br.browse_ir_file(cx);
                                            },
                                        );
                                    },
                                    move |cx, folder| h_open.open_folder(cx, folder),
                                    move |cx, folder| h_toggle.toggle_folder(cx, folder),
                                    move |cx, entry| {
                                        cx.emit(PopupEvent::Close);
                                        h_sel.select_ir_entry(cx, entry);
                                    },
                                );
                            });
                        },
                    )
                },
            )
            .width(Stretch(1.0))
            .height(Pixels(tokens::CONTROL_H));

            let h_next = ir_strip_host.clone();
            ArrowButton::new(cx, move |cx| h_next.step_ir(cx, 1), ArrowDir::Right)
                .width(Pixels(tokens::FX_UNIT_ARROW_W))
                .height(Pixels(tokens::FX_UNIT_ARROW_H))
                .top(Stretch(1.0))
                .bottom(Stretch(1.0));
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Pixels(tokens::CONTROL_H));

        // 3. 20 px Utility Strip: [REV] [NORM] [IR length readout]
        HStack::new(cx, move |cx| {
            let p_rev = toggle_params.clone();
            let g_rev = toggle_gui.clone();
            Button::new(
                cx,
                move |cx| {
                    let setter = ParamSetter::new(g_rev.as_ref());
                    let param = unit_params.reverse(&p_rev);
                    let next = !param.value();
                    setter.begin_set_parameter(param);
                    setter.set_parameter(param, next);
                    setter.end_set_parameter(param);
                    cx.emit(UiKitEvent::ModUiChanged);
                },
                |cx| bold_label(cx, "REV", "fx-subtab-lbl").hoverable(false),
            )
            .class("fx-mb-side-btn")
            .toggle_class(
                "fx-subtab-active",
                toggle_lens
                    .clone()
                    .map(move |p| unit_params.reverse(p).value()),
            )
            .width(Pixels(40.0))
            .height(Pixels(tokens::CONTROL_H));

            let p_norm = toggle_params.clone();
            let g_norm = toggle_gui.clone();
            Button::new(
                cx,
                move |cx| {
                    let setter = ParamSetter::new(g_norm.as_ref());
                    let param = unit_params.normalize(&p_norm);
                    let next = !param.value();
                    setter.begin_set_parameter(param);
                    setter.set_parameter(param, next);
                    setter.end_set_parameter(param);
                    cx.emit(UiKitEvent::ModUiChanged);
                },
                |cx| bold_label(cx, "NORM", "fx-subtab-lbl").hoverable(false),
            )
            .class("fx-mb-side-btn")
            .toggle_class(
                "fx-subtab-active",
                toggle_lens
                    .clone()
                    .map(move |p| unit_params.normalize(p).value()),
            )
            .width(Pixels(46.0))
            .height(Pixels(tokens::CONTROL_H));

            let h_len = toggle_ir_host.clone();
            let len_text = toggle_val_rev.map(move |_| {
                let secs = h_len.active_ir_duration_secs();
                if secs <= 0.0 {
                    "--".to_string()
                } else {
                    format_reverb_decay_secs(secs)
                }
            });
            HStack::new(cx, move |cx| {
                bold_label(cx, len_text, "knob-readout-text")
                    .width(Stretch(1.0))
                    .height(Stretch(1.0))
                    .child_space(Stretch(1.0));
            })
            .class("knob-readout-box")
            .width(Stretch(1.0))
            .height(Pixels(tokens::CONTROL_H));
        })
        .col_between(Pixels(tokens::SPACE_SM))
        .width(Stretch(1.0))
        .height(Pixels(tokens::CONTROL_H));

        // 4. 18 px MAIN | EQ tab bar
        HStack::new(cx, move |cx| {
            for (is_sub, label) in [(false, "MAIN"), (true, "EQ")] {
                let h_click = tab_h.clone();
                let h_cls = tab_h.clone();
                Button::new(
                    cx,
                    move |cx| {
                        h_click.set_subtab(is_sub);
                        cx.emit(UiKitEvent::ModUiChanged);
                    },
                    move |cx| bold_label(cx, label, "fx-subtab-lbl").hoverable(false),
                )
                .class("fx-mb-side-btn")
                .toggle_class(
                    "fx-subtab-active",
                    tab_rev.clone().map(move |_| h_cls.is_subtab() == is_sub),
                )
                .width(Stretch(1.0))
                .height(Pixels(tokens::PILL_H));
            }
        })
        .col_between(Pixels(tokens::SPACE_XS))
        .width(Stretch(1.0))
        .height(Pixels(tokens::PILL_H));

        // 5. Equidistant 2×2 knob grid switching between MAIN (0..4) and EQ (4..8)
        Binding::new(
            cx,
            grid_rev.map(move |_| grid_h.is_subtab()),
            move |cx, sub_lens| {
                let is_eq = sub_lens.get(cx);
                let (defs, bipolar, base_idx) = if is_eq {
                    (eq_defs, [false, false, false, true], 4_usize)
                } else {
                    (main_defs, [false, false, false, false], 0_usize)
                };
                let tab_mod = mod_targets.as_ref().map(|(dests, host, tag)| {
                    (
                        [
                            dests[base_idx],
                            dests[base_idx + 1],
                            dests[base_idx + 2],
                            dests[base_idx + 3],
                        ],
                        host.clone(),
                        *tag,
                    )
                });
                build_2x2_knob_grid(
                    cx,
                    FxType::Convolution,
                    is_eq,
                    bipolar,
                    defs,
                    knob_sz,
                    params_lens.clone(),
                    params.clone(),
                    move |p| unit_params.enabled(p),
                    move |p, idx| unit_params.param(p, base_idx + idx),
                    tab_mod,
                );
            },
        );
    })
    .row_between(Pixels(tokens::SPACE_SM))
    .width(Stretch(1.0))
    .height(Auto);
}
