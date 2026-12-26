use std::f32::consts::PI;
use std::sync::Arc;

use jishyn_dsp::mod_matrix::{ModDestination, ModMatrixSource};
use nih_plug::prelude::Param;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;
use nih_plug_vizia::widgets::RawParamEvent;
use nih_plug_vizia::widgets::param_base::ParamWidgetBase;
use nih_plug_vizia::widgets::util::ModifiersExt;

use crate::shell::{ModUiHost, UiKitEvent};
use crate::theme;

use super::{
    DisabledTooltipFn, DragState, EnabledCheck, KNOB_DRAG_PIXELS, KNOB_FINE_MULTIPLIER,
    ModDepthDrag, ModTargetBinding, ValueFormatter, emit_widget_tooltip, format_mod_range_tooltip,
    handle_mod_depth_move,
};

/// A continuous editor value that has no host parameter ID.
enum KnobValue {
    Host(ParamWidgetBase),
    Local {
        read: Box<dyn Fn() -> f32>,
        write: Box<dyn Fn(f32)>,
        default: f32,
    },
}
impl KnobValue {
    fn modulated_normalized_value(&self) -> f32 {
        match self {
            Self::Host(p) => p.modulated_normalized_value(),
            Self::Local { read, .. } => read(),
        }
    }
    fn unmodulated_normalized_value(&self) -> f32 {
        match self {
            Self::Host(p) => p.unmodulated_normalized_value(),
            Self::Local { read, .. } => read(),
        }
    }
    fn default_normalized_value(&self) -> f32 {
        match self {
            Self::Host(p) => p.default_normalized_value(),
            Self::Local { default, .. } => *default,
        }
    }
    fn begin_set_parameter(&self, cx: &mut EventContext) {
        if let Self::Host(p) = self {
            p.begin_set_parameter(cx)
        }
    }
    fn end_set_parameter(&self, cx: &mut EventContext) {
        if let Self::Host(p) = self {
            p.end_set_parameter(cx)
        }
    }
    fn set_normalized_value(&self, cx: &mut EventContext, n: f32) {
        match self {
            Self::Host(p) => p.set_normalized_value(cx, n),
            Self::Local { write, .. } => {
                write(n);
                cx.emit(UiKitEvent::ModValChanged);
                cx.needs_redraw();
            }
        }
    }
}
/// Skeuomorphic 3D rotary knob widget rendered via `femtovg` (`vizia::vg`).
pub struct RotaryKnob {
    param_base: KnobValue,
    #[cfg(feature = "ui-inspector")]
    param_ptr: Option<nih_plug::prelude::ParamPtr>,
    drag_active: bool,
    drag_state: Option<DragState>,
    mod_depth_drag: Option<ModDepthDrag>,
    scrolled_lines: f32,
    hovered: bool,
    bipolar: bool,
    popout_id: Option<usize>,
    mod_binding: Option<ModTargetBinding>,
    value_formatter: Option<ValueFormatter>,
    enabled_check: Option<EnabledCheck>,
    disabled_tooltip: Option<DisabledTooltipFn>,
    snap_steps: Option<u32>,
    default_override: Option<f32>,
}

pub trait KnobDimExt {
    fn enabled_by<Params, F>(self, params: Arc<Params>, check: F) -> Self
    where
        Params: Send + Sync + 'static,
        F: Fn(&Params) -> bool + Send + Sync + 'static;

    fn disabled_tooltip<Params, F>(self, params: Arc<Params>, fmt: F) -> Self
    where
        Params: Send + Sync + 'static,
        F: Fn(&Params) -> String + Send + Sync + 'static;

    fn snap_steps(self, steps: u32) -> Self;

    fn default_norm(self, val: Option<f32>) -> Self;
}

impl KnobDimExt for Handle<'_, RotaryKnob> {
    fn enabled_by<Params, F>(self, params: Arc<Params>, check: F) -> Self
    where
        Params: Send + Sync + 'static,
        F: Fn(&Params) -> bool + Send + Sync + 'static,
    {
        let pred: EnabledCheck = Arc::new(move || check(&params));
        self.modify(move |knob| knob.enabled_check = Some(pred))
    }

    fn disabled_tooltip<Params, F>(self, params: Arc<Params>, fmt: F) -> Self
    where
        Params: Send + Sync + 'static,
        F: Fn(&Params) -> String + Send + Sync + 'static,
    {
        let formatter: DisabledTooltipFn = Arc::new(move || fmt(&params));
        self.modify(move |knob| knob.disabled_tooltip = Some(formatter))
    }

    fn snap_steps(self, steps: u32) -> Self {
        self.modify(move |knob| knob.snap_steps = (steps > 0).then_some(steps))
    }

    fn default_norm(self, val: Option<f32>) -> Self {
        self.modify(move |knob| knob.default_override = val.map(|v| v.clamp(0.0, 1.0)))
    }
}

impl RotaryKnob {
    fn from_value(
        param_base: KnobValue,
        #[cfg(feature = "ui-inspector")] param_ptr: Option<nih_plug::prelude::ParamPtr>,
        bipolar: bool,
        mod_binding: Option<ModTargetBinding>,
        value_formatter: Option<ValueFormatter>,
    ) -> Self {
        Self {
            param_base,
            #[cfg(feature = "ui-inspector")]
            param_ptr,
            drag_active: false,
            drag_state: None,
            mod_depth_drag: None,
            scrolled_lines: 0.0,
            hovered: false,
            bipolar,
            popout_id: mod_binding
                .as_ref()
                .filter(|mb| mb.tab_tag == crate::fx_rack::popout::POPOUT_MOD_TAG)
                .map(|_| {
                    use std::sync::atomic::{AtomicUsize, Ordering};
                    static NEXT: AtomicUsize = AtomicUsize::new(0);
                    NEXT.fetch_add(1, Ordering::Relaxed)
                }),
            mod_binding,
            value_formatter,
            enabled_check: None,
            disabled_tooltip: None,
            snap_steps: None,
            default_override: None,
        }
    }
    pub(crate) fn local(
        cx: &mut Context,
        read: impl Fn() -> f32 + 'static,
        write: impl Fn(f32) + 'static,
        default: f32,
        bipolar: bool,
        target: Option<(ModDestination, Arc<dyn ModUiHost>, u8)>,
        formatter: ValueFormatter,
    ) -> Handle<'_, Self> {
        Self::from_value(
            KnobValue::Local {
                read: Box::new(read),
                write: Box::new(write),
                default,
            },
            #[cfg(feature = "ui-inspector")]
            None,
            bipolar,
            target.map(|(dest, mod_ui, tab_tag)| ModTargetBinding {
                dest,
                mod_ui,
                tab_tag,
            }),
            Some(formatter),
        )
        .build(cx, |_| {})
        .cursor(CursorIcon::NsResize)
    }
    pub fn new<'a, L, Params, P, FMap>(
        cx: &'a mut Context,
        params: L,
        params_to_param: FMap,
        bipolar: bool,
    ) -> Handle<'a, Self>
    where
        L: Lens<Target = Params> + Clone,
        Params: 'static,
        P: Param + 'static,
        FMap: Fn(&Params) -> &P + Copy + 'static,
    {
        Self::build_inner(cx, params, params_to_param, bipolar, None, None)
    }

    pub fn new_with_formatter<'a, L, Params, P, FMap>(
        cx: &'a mut Context,
        params: L,
        params_to_param: FMap,
        bipolar: bool,
        value_formatter: ValueFormatter,
    ) -> Handle<'a, Self>
    where
        L: Lens<Target = Params> + Clone,
        Params: 'static,
        P: Param + 'static,
        FMap: Fn(&Params) -> &P + Copy + 'static,
    {
        Self::build_inner(
            cx,
            params,
            params_to_param,
            bipolar,
            None,
            Some(value_formatter),
        )
    }

    pub fn new_with_mod<'a, L, Params, P, FMap>(
        cx: &'a mut Context,
        params: L,
        params_to_param: FMap,
        bipolar: bool,
        dest: ModDestination,
        mod_ui: Arc<dyn ModUiHost>,
        tab_tag: u8,
    ) -> Handle<'a, Self>
    where
        L: Lens<Target = Params> + Clone,
        Params: 'static,
        P: Param + 'static,
        FMap: Fn(&Params) -> &P + Copy + 'static,
    {
        Self::build_inner(
            cx,
            params,
            params_to_param,
            bipolar,
            Some(ModTargetBinding {
                dest,
                mod_ui,
                tab_tag,
            }),
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_mod_formatter<'a, L, Params, P, FMap>(
        cx: &'a mut Context,
        params: L,
        params_to_param: FMap,
        bipolar: bool,
        dest: ModDestination,
        mod_ui: Arc<dyn ModUiHost>,
        tab_tag: u8,
        value_formatter: ValueFormatter,
    ) -> Handle<'a, Self>
    where
        L: Lens<Target = Params> + Clone,
        Params: 'static,
        P: Param + 'static,
        FMap: Fn(&Params) -> &P + Copy + 'static,
    {
        Self::build_inner(
            cx,
            params,
            params_to_param,
            bipolar,
            Some(ModTargetBinding {
                dest,
                mod_ui,
                tab_tag,
            }),
            Some(value_formatter),
        )
    }

    pub fn new_with_opt_mod_formatter<'a, L, Params, P, FMap>(
        cx: &'a mut Context,
        params: L,
        params_to_param: FMap,
        bipolar: bool,
        mod_target: Option<(ModDestination, Arc<dyn ModUiHost>, u8)>,
        value_formatter: Option<ValueFormatter>,
    ) -> Handle<'a, Self>
    where
        L: Lens<Target = Params> + Clone,
        Params: 'static,
        P: Param + 'static,
        FMap: Fn(&Params) -> &P + Copy + 'static,
    {
        Self::build_inner(
            cx,
            params,
            params_to_param,
            bipolar,
            mod_target.map(|(dest, mod_ui, tab_tag)| ModTargetBinding {
                dest,
                mod_ui,
                tab_tag,
            }),
            value_formatter,
        )
    }

    fn build_inner<'a, L, Params, P, FMap>(
        cx: &'a mut Context,
        params: L,
        params_to_param: FMap,
        bipolar: bool,
        mod_binding: Option<ModTargetBinding>,
        value_formatter: Option<ValueFormatter>,
    ) -> Handle<'a, Self>
    where
        L: Lens<Target = Params> + Clone,
        Params: 'static,
        P: Param + 'static,
        FMap: Fn(&Params) -> &P + Copy + 'static,
    {
        #[cfg(feature = "ui-inspector")]
        let param_ptr = params.map(move |p| params_to_param(p).as_ptr()).get(cx);
        Self::from_value(
            KnobValue::Host(ParamWidgetBase::new(cx, params.clone(), params_to_param)),
            #[cfg(feature = "ui-inspector")]
            Some(param_ptr),
            bipolar,
            mod_binding,
            value_formatter,
        )
        .build(
            cx,
            ParamWidgetBase::build_view(params, params_to_param, move |cx, param_data| {
                let norm_lens = param_data.make_lens(|param| param.modulated_normalized_value());
                Binding::new(cx, norm_lens, |cx, _| {
                    cx.needs_redraw();
                    Element::new(cx).hoverable(false);
                });
            }),
        )
        .cursor(CursorIcon::NsResize)
    }

    #[cfg(feature = "ui-inspector")]
    #[inline]
    pub fn inspector_param_ptr(&self) -> Option<nih_plug::prelude::ParamPtr> {
        self.param_ptr
    }

    #[cfg(feature = "ui-inspector")]
    #[inline]
    pub fn inspector_enabled(&self) -> bool {
        self.enabled_check.as_ref().is_none_or(|check| check())
    }

    #[cfg(feature = "ui-inspector")]
    pub fn inspector_text(&self) -> String {
        let norm = self.param_base.modulated_normalized_value();
        self.format_norm_value(norm, None)
    }

    #[cfg(feature = "ui-inspector")]
    #[inline]
    pub fn inspector_mod_dest(&self) -> Option<ModDestination> {
        self.mod_binding.as_ref().map(|m| m.dest)
    }

    fn format_norm_value(&self, norm: f32, mod_offset: Option<f32>) -> String {
        let clamped = norm.clamp(0.0, 1.0);
        if let Some(ref fmt) = self.value_formatter {
            fmt(clamped, mod_offset)
        } else {
            match &self.param_base {
                KnobValue::Host(p) => p.normalized_value_to_string(clamped, true),
                KnobValue::Local { .. } => clamped.to_string(),
            }
        }
    }

    fn format_tooltip_text(&self) -> String {
        if let (Some(md), Some(mb)) = (self.mod_depth_drag, self.mod_binding.as_ref()) {
            let base_norm = self
                .param_base
                .unmodulated_normalized_value()
                .clamp(0.0, 1.0);
            format_mod_range_tooltip(base_norm, mb, md, |n, off| self.format_norm_value(n, off))
        } else if let Some(md) = self.mod_depth_drag {
            format!("Mod: {:+.0}%", md.start_depth * 100.0)
        } else if !self.drag_active {
            if let (Some(check), Some(disabled_fmt)) = (&self.enabled_check, &self.disabled_tooltip)
            {
                if !check() {
                    return disabled_fmt();
                }
            }
            self.format_norm_value(self.param_base.modulated_normalized_value(), None)
        } else {
            self.format_norm_value(self.param_base.modulated_normalized_value(), None)
        }
    }

    fn emit_tooltip(&self, cx: &mut EventContext) {
        emit_widget_tooltip(cx, self.format_tooltip_text());
    }

    fn is_on_mod_collar(&self, cx: &EventContext, x: f32, y: f32) -> bool {
        let Some(ref mb) = self.mod_binding else {
            return false;
        };
        if mb.mod_ui.primary_slot_for_dest(mb.dest).is_none() {
            return false;
        }
        let bounds = cx.bounds();
        let dpx = cx.scale_factor();
        let center_x = bounds.x + bounds.w * 0.5;
        let center_y = bounds.y + bounds.h * 0.52;
        let max_r = (bounds.w.min(bounds.h) * 0.5) - 2.0 * dpx;
        let mod_ring_r = max_r * 0.99;
        let arc_r = (max_r * 0.81).min(mod_ring_r - 3.6 * dpx);
        (x - center_x).hypot(y - center_y) > (arc_r + 0.4 * dpx)
    }

    fn cancel_active_drag(&mut self, cx: &mut EventContext) {
        if self.drag_active || self.mod_depth_drag.is_some() {
            let was_param_drag = self.drag_active;
            self.drag_active = false;
            self.drag_state = None;
            self.mod_depth_drag = None;
            cx.release();
            cx.unlock_cursor_icon();
            cx.set_active(false);
            if was_param_drag {
                self.param_base.end_set_parameter(cx);
            }
            cx.emit(UiKitEvent::HideTooltip);
            cx.needs_redraw();
        }
    }

    fn reset_to_default(&mut self, cx: &mut EventContext) {
        self.cancel_active_drag(cx);
        let target = self
            .default_override
            .unwrap_or_else(|| self.param_base.default_normalized_value())
            .clamp(0.0, 1.0);
        self.param_base.begin_set_parameter(cx);
        self.param_base.set_normalized_value(cx, target);
        self.param_base.end_set_parameter(cx);
        if self.hovered {
            self.emit_tooltip(cx);
        }
        cx.needs_redraw();
    }
}

impl View for RotaryKnob {
    fn element(&self) -> Option<&'static str> {
        Some("rotary-knob")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|raw_param_event, _| {
            if let RawParamEvent::ParametersChanged = raw_param_event {
                if self.hovered || self.drag_active {
                    self.emit_tooltip(cx);
                }
                cx.needs_redraw();
            }
        });

        event.map(|window_event, meta| match window_event {
            WindowEvent::MouseOver => {
                self.hovered = true;
                self.emit_tooltip(cx);
                cx.needs_redraw();
            }
            WindowEvent::MouseOut => {
                self.hovered = false;
                if !self.drag_active && self.mod_depth_drag.is_none() {
                    cx.emit(UiKitEvent::HideTooltip);
                }
                cx.needs_redraw();
            }
            WindowEvent::MouseDown(MouseButton::Left)
            | WindowEvent::MouseTripleClick(MouseButton::Left) => {
                if !super::pointer_inside_control(cx) {
                    return;
                }
                if cx.modifiers().command() || cx.modifiers().contains(Modifiers::CTRL) {
                    self.reset_to_default(cx);
                    meta.consume();
                    return;
                }
                if let Some(ref mb) = self.mod_binding {
                    if let Some((slot_idx, slot)) = mb.mod_ui.primary_slot_for_dest(mb.dest) {
                        if cx.modifiers().contains(Modifiers::ALT)
                            || self.is_on_mod_collar(cx, cx.mouse().cursorx, cx.mouse().cursory)
                        {
                            self.mod_depth_drag = Some(ModDepthDrag {
                                slot_idx,
                                start_y: cx.mouse().cursory,
                                start_depth: slot.depth,
                            });
                            mb.mod_ui.focus_slot(mb.dest, slot_idx);
                            super::capture_parameter_drag(cx, Self::cancel_active_drag);
                            cx.emit(UiKitEvent::ModUiChanged);
                            self.emit_tooltip(cx);
                            cx.needs_redraw();
                            meta.consume();
                            return;
                        }
                    }
                }
                self.drag_active = true;
                super::capture_parameter_drag(cx, Self::cancel_active_drag);
                self.param_base.begin_set_parameter(cx);
                self.drag_state = Some(DragState {
                    start_y: cx.mouse().cursory,
                    start_val: self.param_base.unmodulated_normalized_value(),
                });
                self.emit_tooltip(cx);
                cx.needs_redraw();
                meta.consume();
            }
            WindowEvent::MouseDoubleClick(MouseButton::Left)
                if super::pointer_inside_control(cx) =>
            {
                self.reset_to_default(cx);
                meta.consume();
            }
            WindowEvent::MouseDown(MouseButton::Right)
            | WindowEvent::MouseDoubleClick(MouseButton::Right)
            | WindowEvent::MouseTripleClick(MouseButton::Right) => {
                if let Some(ref mb) = self.mod_binding {
                    if cx.modifiers().shift() {
                        if mb.mod_ui.remove_primary_slot_for_dest(mb.dest) {
                            cx.emit(UiKitEvent::ModUiChanged);
                            cx.needs_redraw();
                            meta.consume();
                            return;
                        }
                    } else if mb.mod_ui.has_slots_for_dest(mb.dest) {
                        let bounds = cx.bounds();
                        let scale = cx.scale_factor().max(0.01);
                        cx.emit(UiKitEvent::ShowModContextMenu(
                            mb.dest,
                            bounds.x / scale,
                            (bounds.y + bounds.h + 4.0) / scale,
                        ));
                        cx.needs_redraw();
                        meta.consume();
                        return;
                    }
                }
                self.reset_to_default(cx);
                meta.consume();
            }
            WindowEvent::MouseUp(MouseButton::Left)
                if self.drag_active || self.mod_depth_drag.is_some() =>
            {
                self.cancel_active_drag(cx);
                if self.hovered {
                    self.emit_tooltip(cx);
                }
                meta.consume();
            }
            WindowEvent::MouseMove(_, y) => {
                if handle_mod_depth_move(&mut self.mod_depth_drag, &self.mod_binding, cx, *y) {
                    self.emit_tooltip(cx);
                    meta.consume();
                    return;
                }
                if self.drag_active {
                    let state = self.drag_state.get_or_insert(DragState {
                        start_y: *y,
                        start_val: self.param_base.unmodulated_normalized_value(),
                    });

                    let sensitivity = if cx.modifiers().shift() {
                        KNOB_FINE_MULTIPLIER
                    } else {
                        1.0
                    };

                    let dy = (state.start_y - *y) / (KNOB_DRAG_PIXELS * cx.scale_factor());
                    let raw_val = (state.start_val + dy * sensitivity).clamp(0.0, 1.0);
                    let out_val = match self.snap_steps {
                        Some(steps) if steps > 0 && !cx.modifiers().shift() => {
                            (raw_val * steps as f32).round() / steps as f32
                        }
                        _ => raw_val,
                    };
                    self.param_base.set_normalized_value(cx, out_val);

                    state.start_y = *y;
                    state.start_val = raw_val;

                    self.emit_tooltip(cx);
                    cx.needs_redraw();
                    meta.consume();
                }
            }
            WindowEvent::MouseScroll(_scroll_x, scroll_y) => {
                if super::is_scroll_wheel_guarded(cx.mouse().cursorx, cx.mouse().cursory) {
                    return;
                }
                self.scrolled_lines += scroll_y;
                if self.scrolled_lines.abs() >= 0.5 {
                    let finer = cx.modifiers().shift();
                    if !self.drag_active {
                        self.param_base.begin_set_parameter(cx);
                    }

                    let current = self.param_base.unmodulated_normalized_value();
                    let next = match self.snap_steps {
                        Some(steps) if steps > 0 && !finer => {
                            let cur_step = (current * steps as f32).round();
                            let dir = self.scrolled_lines.signum();
                            ((cur_step + dir) / steps as f32).clamp(0.0, 1.0)
                        }
                        _ => {
                            let step = if finer { 0.004 } else { 0.02 };
                            (current + self.scrolled_lines * step).clamp(0.0, 1.0)
                        }
                    };
                    self.param_base.set_normalized_value(cx, next);
                    self.scrolled_lines = 0.0;

                    if !self.drag_active {
                        self.param_base.end_set_parameter(cx);
                    }
                    if self.hovered || self.drag_active {
                        self.emit_tooltip(cx);
                    }
                    cx.needs_redraw();
                }
                meta.consume();
            }
            _ => {}
        });
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w <= 0.0 || bounds.h <= 0.0 {
            return;
        }

        let dpx = cx.scale_factor();
        let center_x = bounds.x + bounds.w * 0.5;
        let center_y = bounds.y + bounds.h * 0.52;
        let max_r = (bounds.w.min(bounds.h) * 0.5) - 2.0 * dpx;

        let mod_ring_r = max_r * 0.99;
        let arc_r = (max_r * 0.81).min(mod_ring_r - 3.6 * dpx);
        let body_r = arc_r * 0.78;
        let cap_r = body_r * 0.80;

        let norm = self.param_base.modulated_normalized_value().clamp(0.0, 1.0);

        let start_angle = 0.75 * PI;
        let sweep_angle = 1.50 * PI;
        let end_angle = start_angle + sweep_angle;
        let val_angle = start_angle + norm * sweep_angle;

        let pal = theme::current_palette(cx);

        if let Some(ref mb) = self.mod_binding {
            if let Some(id) = self.popout_id {
                mb.mod_ui.register_popout_knob(id, mb.dest, bounds);
            } else {
                mb.mod_ui.register_drop_rect(mb.dest, mb.tab_tag, bounds);
            }
            let drag_src = mb.mod_ui.dragging_source();
            if drag_src != ModMatrixSource::None {
                let (sr, sg, sb) = theme::mod_source_rgb(&pal, drag_src);
                let is_hover = mb.mod_ui.is_drop_target(mb.dest);
                let mut ring = vg::Path::new();
                ring.circle(center_x, center_y, mod_ring_r + 1.0 * dpx);
                let mut ring_paint =
                    vg::Paint::color(vg::Color::rgba(sr, sg, sb, if is_hover { 245 } else { 80 }));
                ring_paint.set_line_width((if is_hover { 2.2 } else { 1.1 }) * dpx);
                canvas.stroke_path(&ring, &ring_paint);
            }
        }

        let is_enabled = self.enabled_check.as_ref().is_none_or(|check| check());

        let num_ticks = 9;
        for i in 0..num_ticks {
            let t = i as f32 / (num_ticks - 1) as f32;
            let a = start_angle + t * sweep_angle;
            let r_in = arc_r - 1.4 * dpx;
            let r_out = arc_r + 1.4 * dpx;
            let mut tick = vg::Path::new();
            tick.move_to(center_x + a.cos() * r_in, center_y + a.sin() * r_in);
            tick.line_to(center_x + a.cos() * r_out, center_y + a.sin() * r_out);
            let is_major = i == 0 || i == num_ticks - 1 || i == num_ticks / 2;
            let mut paint = if is_enabled {
                if is_major {
                    vg::Paint::color(theme::vg_color(&pal.text_muted, 200))
                } else {
                    vg::Paint::color(theme::vg_color(&pal.text_dim, 145))
                }
            } else if is_major {
                vg::Paint::color(theme::vg_color(&pal.text_dim, 85))
            } else {
                vg::Paint::color(theme::vg_color(&pal.text_dim, 55))
            };
            paint.set_line_width((if is_major { 1.1 } else { 0.8 }) * dpx);
            canvas.stroke_path(&tick, &paint);
        }

        let mut track_path = vg::Path::new();
        track_path.arc(
            center_x,
            center_y,
            arc_r,
            start_angle,
            end_angle,
            vg::Solidity::Hole,
        );
        let mut track_paint = vg::Paint::color(theme::vg_color(&pal.knob_track, 245));
        track_paint.set_line_width(2.8 * dpx);
        track_paint.set_line_cap(vg::LineCap::Round);
        canvas.stroke_path(&track_path, &track_paint);

        let (ar, ag, ab) = if is_enabled {
            pal.accent_rgb()
        } else {
            theme::hex_to_rgb(&pal.text_dim)
        };
        let (arc_a0, arc_a1) = if self.bipolar {
            let mid_angle = start_angle + 0.5 * sweep_angle;
            if val_angle >= mid_angle {
                (mid_angle, val_angle)
            } else {
                (val_angle, mid_angle)
            }
        } else {
            (start_angle, val_angle)
        };

        if (arc_a1 - arc_a0).abs() > 0.015 {
            if is_enabled {
                let mut glow_path = vg::Path::new();
                glow_path.arc(
                    center_x,
                    center_y,
                    arc_r,
                    arc_a0,
                    arc_a1,
                    vg::Solidity::Hole,
                );
                let mut glow_paint = vg::Paint::color(vg::Color::rgba(ar, ag, ab, 80));
                glow_paint.set_line_width(5.5 * dpx);
                glow_paint.set_line_cap(vg::LineCap::Round);
                canvas.stroke_path(&glow_path, &glow_paint);
            }

            let mut val_path = vg::Path::new();
            val_path.arc(
                center_x,
                center_y,
                arc_r,
                arc_a0,
                arc_a1,
                vg::Solidity::Hole,
            );
            let mut val_paint = vg::Paint::color(vg::Color::rgba(
                ar,
                ag,
                ab,
                if is_enabled { 250 } else { 150 },
            ));
            val_paint.set_line_width(2.4 * dpx);
            val_paint.set_line_cap(vg::LineCap::Round);
            canvas.stroke_path(&val_path, &val_paint);
        }

        let mut shadow_path = vg::Path::new();
        shadow_path.circle(center_x, center_y + 2.4 * dpx, body_r * 1.03);
        let shadow_paint = vg::Paint::radial_gradient(
            center_x,
            center_y + 2.4 * dpx,
            body_r * 0.5,
            body_r * 1.12,
            vg::Color::rgba(14, 11, 8, if is_enabled { 200 } else { 110 }),
            vg::Color::rgba(14, 11, 8, 0),
        );
        canvas.fill_path(&shadow_path, &shadow_paint);

        let mut body_path = vg::Path::new();
        body_path.circle(center_x, center_y, body_r);
        let body_paint = vg::Paint::linear_gradient(
            center_x,
            center_y - body_r,
            center_x,
            center_y + body_r,
            if is_enabled {
                theme::vg_lerp(&pal.border_light, &pal.text_muted, 0.25, 255)
            } else {
                theme::vg_lerp(&pal.panel_header_bg, &pal.border_light, 0.35, 255)
            },
            if is_enabled {
                theme::vg_color(&pal.knob_body, 255)
            } else {
                theme::vg_lerp(&pal.knob_body, &pal.panel_bg, 0.25, 255)
            },
        );
        canvas.fill_path(&body_path, &body_paint);

        let mut rim_stroke = vg::Paint::color(if self.hovered || self.drag_active {
            vg::Color::rgba(ar, ag, ab, if is_enabled { 210 } else { 145 })
        } else {
            theme::vg_color(&pal.border_dark, 235)
        });
        rim_stroke.set_line_width(1.1 * dpx);
        canvas.stroke_path(&body_path, &rim_stroke);

        let (cap_hi, cap_lo) = if is_enabled {
            if self.hovered || self.drag_active {
                (
                    theme::vg_lerp(&pal.border_light, &pal.text_bright, 0.45, 255),
                    theme::vg_lerp(&pal.knob_body, &pal.panel_header_bg, 0.55, 255),
                )
            } else {
                (
                    theme::vg_lerp(&pal.border_light, &pal.text_muted, 0.40, 255),
                    theme::vg_lerp(&pal.knob_body, &pal.panel_header_bg, 0.35, 255),
                )
            }
        } else if self.hovered || self.drag_active {
            (
                theme::vg_lerp(&pal.panel_header_bg, &pal.text_muted, 0.25, 255),
                theme::vg_lerp(&pal.knob_body, &pal.panel_header_bg, 0.20, 255),
            )
        } else {
            (
                theme::vg_lerp(&pal.panel_header_bg, &pal.text_muted, 0.15, 255),
                theme::vg_color(&pal.knob_body, 255),
            )
        };
        let mut cap_path = vg::Path::new();
        cap_path.circle(center_x, center_y, cap_r);
        let cap_paint = vg::Paint::radial_gradient(
            center_x - cap_r * 0.3,
            center_y - cap_r * 0.35,
            cap_r * 0.08,
            cap_r * 1.1,
            cap_hi,
            cap_lo,
        );
        canvas.fill_path(&cap_path, &cap_paint);

        let p_in = cap_r * 0.24;
        let p_out = cap_r * 0.88;
        let px0 = center_x + val_angle.cos() * p_in;
        let py0 = center_y + val_angle.sin() * p_in;
        let px1 = center_x + val_angle.cos() * p_out;
        let py1 = center_y + val_angle.sin() * p_out;

        let mut ptr_path = vg::Path::new();
        ptr_path.move_to(px0, py0);
        ptr_path.line_to(px1, py1);
        let mut ptr_paint = vg::Paint::color(if is_enabled {
            theme::vg_color(&pal.text_bright, 255)
        } else {
            theme::vg_color(&pal.text_dim, 140)
        });
        ptr_paint.set_line_width(1.8 * dpx);
        ptr_paint.set_line_cap(vg::LineCap::Round);
        canvas.stroke_path(&ptr_path, &ptr_paint);

        // Radial modulation collar: always show recessed track + live combined dot when modulated,
        // and draw the colored range arc + end-cap tick exclusively for the active modulation pill.
        if let Some(ref mb) = self.mod_binding {
            if mb.mod_ui.has_slots_for_dest(mb.dest) {
                let mut mod_track = vg::Path::new();
                mod_track.arc(
                    center_x,
                    center_y,
                    mod_ring_r,
                    start_angle,
                    end_angle,
                    vg::Solidity::Hole,
                );
                let mut mod_track_paint = vg::Paint::color(theme::vg_color(&pal.knob_track, 235));
                mod_track_paint.set_line_width(3.4 * dpx);
                mod_track_paint.set_line_cap(vg::LineCap::Round);
                canvas.stroke_path(&mod_track, &mod_track_paint);

                let base_norm = self
                    .param_base
                    .unmodulated_normalized_value()
                    .clamp(0.0, 1.0);
                let active_slot = mb.mod_ui.active_slot_for_dest(mb.dest).map(|(_, s)| s);

                if let Some(slot) = active_slot {
                    let arc_active = is_enabled && !slot.bypassed;
                    let (sr, sg, sb) = if arc_active {
                        theme::mod_source_rgb(&pal, slot.source)
                    } else {
                        theme::hex_to_rgb(&pal.text_dim)
                    };
                    let target_norm = (base_norm + slot.depth).clamp(0.0, 1.0);
                    let (lo_norm, hi_norm) = if slot.bipolar {
                        let span = slot.depth.abs();
                        (
                            (base_norm - span).clamp(0.0, 1.0),
                            (base_norm + span).clamp(0.0, 1.0),
                        )
                    } else {
                        (base_norm.min(target_norm), base_norm.max(target_norm))
                    };
                    if (hi_norm - lo_norm) > 0.004 {
                        let a0 = start_angle + lo_norm * sweep_angle;
                        let a1 = start_angle + hi_norm * sweep_angle;
                        if arc_active {
                            let mut mglow = vg::Path::new();
                            mglow.arc(center_x, center_y, mod_ring_r, a0, a1, vg::Solidity::Hole);
                            let mut mglow_paint = vg::Paint::color(vg::Color::rgba(sr, sg, sb, 75));
                            mglow_paint.set_line_width(4.2 * dpx);
                            mglow_paint.set_line_cap(vg::LineCap::Round);
                            canvas.stroke_path(&mglow, &mglow_paint);
                        }

                        let mut mpath = vg::Path::new();
                        mpath.arc(center_x, center_y, mod_ring_r, a0, a1, vg::Solidity::Hole);
                        let mut mpaint = vg::Paint::color(vg::Color::rgba(
                            sr,
                            sg,
                            sb,
                            if arc_active {
                                248
                            } else if slot.bypassed {
                                75
                            } else {
                                155
                            },
                        ));
                        mpaint.set_line_width(2.2 * dpx);
                        mpaint.set_line_cap(vg::LineCap::Round);
                        canvas.stroke_path(&mpath, &mpaint);
                    }

                    // Bright radial end-cap tick marking active source's modulation endpoint
                    let cap_angle = start_angle + target_norm * sweep_angle;
                    let tx0 = center_x + cap_angle.cos() * (mod_ring_r - 2.2 * dpx);
                    let ty0 = center_y + cap_angle.sin() * (mod_ring_r - 2.2 * dpx);
                    let tx1 = center_x + cap_angle.cos() * (mod_ring_r + 2.2 * dpx);
                    let ty1 = center_y + cap_angle.sin() * (mod_ring_r + 2.2 * dpx);
                    let mut end_tick = vg::Path::new();
                    end_tick.move_to(tx0, ty0);
                    end_tick.line_to(tx1, ty1);
                    let mut tick_paint = vg::Paint::color(if arc_active {
                        theme::vg_color(&pal.text_bright, 255)
                    } else {
                        theme::vg_color(&pal.text_dim, 165)
                    });
                    tick_paint.set_line_width(1.7 * dpx);
                    tick_paint.set_line_cap(vg::LineCap::Round);
                    canvas.stroke_path(&end_tick, &tick_paint);
                }

                let live_offset = mb.mod_ui.dest_offset(mb.dest);
                let live_norm = (base_norm + live_offset).clamp(0.0, 1.0);
                let live_angle = start_angle + live_norm * sweep_angle;
                let (dr, dg, db) = match active_slot {
                    Some(slot) if is_enabled && !slot.bypassed => {
                        theme::mod_source_rgb(&pal, slot.source)
                    }
                    _ => theme::hex_to_rgb(&pal.text_muted),
                };
                let lx = center_x + live_angle.cos() * mod_ring_r;
                let ly = center_y + live_angle.sin() * mod_ring_r;
                let mut dot = vg::Path::new();
                dot.circle(lx, ly, 2.3 * dpx);
                canvas.fill_path(
                    &dot,
                    &vg::Paint::color(if is_enabled {
                        theme::vg_color(
                            &pal.text_bright,
                            if active_slot.is_some() { 255 } else { 205 },
                        )
                    } else {
                        theme::vg_color(&pal.text_dim, 165)
                    }),
                );
                let mut dot_ring = vg::Paint::color(vg::Color::rgb(dr, dg, db));
                dot_ring.set_line_width(1.2 * dpx);
                canvas.stroke_path(&dot, &dot_ring);
            }
        }
    }
}

impl Drop for RotaryKnob {
    fn drop(&mut self) {
        if let Some(ref mb) = self.mod_binding {
            if let Some(id) = self.popout_id {
                mb.mod_ui.unregister_popout_knob(id);
            } else {
                mb.mod_ui.unregister_drop_rect(mb.dest);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nih_plug::prelude::{FloatParam, FloatRange};
    use nih_plug_vizia::vizia::backend::BackendContext;
    use std::{cell::Cell, rc::Rc};

    #[derive(Lens)]
    struct Controls {
        gain: Arc<FloatParam>,
    }

    impl Model for Controls {}

    #[test]
    fn lost_mouse_up_ends_knob_gesture_once() {
        let mut cx = Context::new(WindowSize::new(200, 200), 1.0);
        Controls {
            gain: Arc::new(FloatParam::new(
                "Gain",
                0.5,
                FloatRange::Linear { min: 0., max: 1. },
            )),
        }
        .build(&mut cx);
        let knob = RotaryKnob::new(&mut cx, Controls::gain, |p| p.as_ref(), false).entity();
        let other = Element::new(&mut cx).entity();
        let mut context = EventContext::new_with_current(&mut cx, knob);
        let (x, y) = (context.mouse().cursorx, context.mouse().cursory);
        context.set_bounds(BoundingBox::from_min_max(
            x - 10.,
            y - 10.,
            x + 10.,
            y + 10.,
        ));

        let counts = Rc::new(Cell::new((0, 0)));
        let observed = counts.clone();
        cx.add_global_listener(move |_, event| {
            event.map(|e, _| {
                let (begin, end) = observed.get();
                match e {
                    RawParamEvent::BeginSetParameter(_) => observed.set((begin + 1, end)),
                    RawParamEvent::EndSetParameter(_) => observed.set((begin, end + 1)),
                    _ => {}
                }
            });
        });

        // Direct delivery simulates a press without changing the backend's released state.
        // Never send MouseUp until after the recovery event.
        let send = |cx: &mut Context, target, event| {
            let mut backend = BackendContext::new_with_event_manager(cx);
            backend.send_event(Event::new(event).origin(knob).direct(target));
            backend.process_events();
        };
        for (target, event) in [
            (knob, WindowEvent::MouseMove(x, y)),
            (knob, WindowEvent::FocusOut),
            (other, WindowEvent::MouseDown(MouseButton::Left)),
            (Entity::root(), WindowEvent::WindowClose),
        ] {
            counts.set((0, 0));
            send(&mut cx, knob, WindowEvent::MouseDown(MouseButton::Left));
            assert!(EventContext::new(&mut cx).is_cursor_icon_locked());
            assert_eq!(counts.get(), (1, 0));
            send(&mut cx, target, event);
            assert!(!EventContext::new(&mut cx).is_cursor_icon_locked());
            assert_eq!(counts.get(), (1, 1));
            send(&mut cx, knob, WindowEvent::MouseUp(MouseButton::Left));
            assert_eq!(counts.get(), (1, 1));
        }
    }
}
