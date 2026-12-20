use nih_plug::prelude::Param;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;
use nih_plug_vizia::widgets::RawParamEvent;
use nih_plug_vizia::widgets::param_base::ParamWidgetBase;
use nih_plug_vizia::widgets::util::ModifiersExt;

use crate::controls::bold_label;
use crate::shell::UiKitEvent;
use crate::theme;

/// Skeuomorphic illuminated hardware push-button / LED switch.
pub struct LedToggleSwitch {
    param_base: ParamWidgetBase,
    #[cfg(feature = "ui-inspector")]
    param_ptr: nih_plug::prelude::ParamPtr,
    #[cfg(feature = "ui-inspector")]
    off_label: &'static str,
    #[cfg(feature = "ui-inspector")]
    on_label: &'static str,
    inverted: bool,
    centered_led: bool,
    inline: bool,
    hovered: bool,
    parent_dimmed: Option<Box<dyn Fn() -> bool>>,
    on_cmd_click: Option<Box<dyn Fn(&mut EventContext) + Send + Sync>>,
}

pub trait LedToggleSwitchExt {
    /// Draw just the indicator inside an existing control.
    fn inline(self) -> Self;

    /// Dim a child switch without disabling hit testing or changing its parameter.
    fn dimmed_when(self, check: impl Fn() -> bool + 'static) -> Self;

    /// Overrides `Cmd/Ctrl + Left-Click` on this switch (instead of resetting to default).
    fn on_cmd_click<F>(self, cb: F) -> Self
    where
        F: Fn(&mut EventContext) + Send + Sync + 'static;
}

impl LedToggleSwitchExt for Handle<'_, LedToggleSwitch> {
    fn inline(self) -> Self {
        self.modify(|sw| sw.inline = true)
    }

    fn dimmed_when(self, check: impl Fn() -> bool + 'static) -> Self {
        self.modify(move |sw| sw.parent_dimmed = Some(Box::new(check)))
    }

    fn on_cmd_click<F>(self, cb: F) -> Self
    where
        F: Fn(&mut EventContext) + Send + Sync + 'static,
    {
        self.modify(move |sw| sw.on_cmd_click = Some(Box::new(cb)))
    }
}

impl LedToggleSwitch {
    pub fn new<'a, L, Params, P, FMap>(
        cx: &'a mut Context,
        params: L,
        params_to_param: FMap,
        off_label: &'static str,
        on_label: &'static str,
    ) -> Handle<'a, Self>
    where
        L: Lens<Target = Params> + Clone,
        Params: 'static,
        P: Param + 'static,
        FMap: Fn(&Params) -> &P + Copy + 'static,
    {
        Self::with_polarity(cx, params, params_to_param, off_label, on_label, false)
    }
    /// Invert the indicator for active-low parameters such as mute.
    pub fn with_polarity<'a, L, Params, P, FMap>(
        cx: &'a mut Context,
        params: L,
        params_to_param: FMap,
        off_label: &'static str,
        on_label: &'static str,
        inverted: bool,
    ) -> Handle<'a, Self>
    where
        L: Lens<Target = Params> + Clone,
        Params: 'static,
        P: Param + 'static,
        FMap: Fn(&Params) -> &P + Copy + 'static,
    {
        let text_params = params.clone();
        let centered_led = off_label.is_empty() && on_label.is_empty();
        #[cfg(feature = "ui-inspector")]
        let param_ptr = params.map(move |p| params_to_param(p).as_ptr()).get(cx);
        Self {
            param_base: ParamWidgetBase::new(cx, params.clone(), params_to_param),
            #[cfg(feature = "ui-inspector")]
            param_ptr,
            #[cfg(feature = "ui-inspector")]
            off_label,
            #[cfg(feature = "ui-inspector")]
            on_label,
            inverted,
            centered_led,
            inline: false,
            hovered: false,
            parent_dimmed: None,
            on_cmd_click: None,
        }
        .build(cx, move |cx| {
            if centered_led {
                return;
            }
            let text_lens =
                ParamWidgetBase::make_lens(text_params, params_to_param, move |param| {
                    if (param.modulated_normalized_value() >= 0.5) != inverted {
                        on_label
                    } else {
                        off_label
                    }
                });
            HStack::new(cx, move |cx| {
                Element::new(cx)
                    .width(Pixels(9.0))
                    .height(Stretch(1.0))
                    .hoverable(false);
                bold_label(cx, text_lens, "switch-label")
                    .width(Auto)
                    .height(Stretch(1.0))
                    .top(Pixels(1.0))
                    .bottom(Pixels(0.0))
                    .child_top(Stretch(1.0))
                    .child_bottom(Stretch(1.0))
                    .hoverable(false);
            })
            .width(Stretch(1.0))
            .height(Stretch(1.0))
            .child_top(Stretch(1.0))
            .child_bottom(Stretch(1.0))
            .child_left(Pixels(3.0))
            .child_right(Pixels(3.0))
            .col_between(Pixels(2.0))
            .hoverable(false);
        })
        .cursor(CursorIcon::Hand)
        .checked(ParamWidgetBase::make_lens(
            params,
            params_to_param,
            move |param| (param.modulated_normalized_value() >= 0.5) != inverted,
        ))
    }

    #[cfg(feature = "ui-inspector")]
    #[inline]
    pub fn inspector_param_ptr(&self) -> nih_plug::prelude::ParamPtr {
        self.param_ptr
    }

    #[cfg(feature = "ui-inspector")]
    pub fn inspector_text(&self) -> String {
        if (self.param_base.modulated_normalized_value() >= 0.5) != self.inverted {
            self.on_label.to_string()
        } else {
            self.off_label.to_string()
        }
    }

    fn toggle(&self, cx: &mut EventContext) {
        let current = self.param_base.unmodulated_normalized_value();
        let next = if current >= 0.5 { 0.0 } else { 1.0 };
        self.param_base.begin_set_parameter(cx);
        self.param_base.set_normalized_value(cx, next);
        self.param_base.end_set_parameter(cx);
        cx.needs_redraw();
    }
}

impl View for LedToggleSwitch {
    fn element(&self) -> Option<&'static str> {
        Some("led-toggle")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|raw_param_event, _| {
            if let RawParamEvent::ParametersChanged = raw_param_event {
                cx.set_checked(
                    (self.param_base.modulated_normalized_value() >= 0.5) != self.inverted,
                );
                cx.needs_redraw();
            }
        });

        event.map(|window_event, meta| match window_event {
            WindowEvent::MouseOver => {
                self.hovered = true;
                cx.needs_redraw();
            }
            WindowEvent::MouseOut => {
                self.hovered = false;
                cx.needs_redraw();
            }
            WindowEvent::MouseDown(MouseButton::Left)
            | WindowEvent::MouseDoubleClick(MouseButton::Left)
            | WindowEvent::MouseTripleClick(MouseButton::Left) => {
                if cx.modifiers().command() || cx.modifiers().contains(Modifiers::CTRL) {
                    if let Some(ref cb) = self.on_cmd_click {
                        cb(cx);
                    } else {
                        let def = self.param_base.default_normalized_value();
                        self.param_base.begin_set_parameter(cx);
                        self.param_base.set_normalized_value(cx, def);
                        self.param_base.end_set_parameter(cx);
                        cx.emit(UiKitEvent::ModUiChanged);
                        cx.needs_redraw();
                    }
                } else {
                    self.toggle(cx);
                    cx.emit(UiKitEvent::ModUiChanged);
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
        let pal = theme::current_palette(cx);
        let is_on = (self.param_base.modulated_normalized_value() >= 0.5) != self.inverted;
        let dimmed = !is_on || self.parent_dimmed.as_ref().is_some_and(|check| check());
        let (ar, ag, ab) = pal.accent_rgb();

        if !self.inline {
            let r = 3.0 * dpx;
            let mut bg = vg::Path::new();
            bg.rounded_rect(bounds.x, bounds.y, bounds.w, bounds.h, r);

            let housing_color = if self.hovered {
                theme::vg_color(&pal.surface_mid, 255)
            } else if dimmed {
                theme::vg_color(&pal.border_dark, 255)
            } else {
                theme::vg_color(&pal.surface_dark, 255)
            };
            canvas.fill_path(&bg, &vg::Paint::color(housing_color));

            let mut border = vg::Paint::color(if self.hovered {
                theme::vg_color(&pal.accent_primary, 255)
            } else if dimmed {
                theme::vg_color(&pal.panel_bg, 255)
            } else {
                theme::vg_color(&pal.border_light, 255)
            });
            border.set_line_width(1.0 * dpx);
            canvas.stroke_path(&bg, &border);
        }

        let led_x = if self.centered_led {
            bounds.x + bounds.w * 0.5
        } else {
            bounds.x + 8.0 * dpx
        };
        let led_y = bounds.y + bounds.h * 0.5;
        let led_r = 2.8 * dpx;

        if is_on && !dimmed {
            let mut glow = vg::Path::new();
            glow.circle(led_x, led_y, led_r * 1.9);
            let glow_paint = vg::Paint::radial_gradient(
                led_x,
                led_y,
                led_r * 0.4,
                led_r * 1.9,
                vg::Color::rgba(ar, ag, ab, 95),
                vg::Color::rgba(ar, ag, ab, 0),
            );
            canvas.fill_path(&glow, &glow_paint);
        }

        let mut lamp = vg::Path::new();
        lamp.circle(led_x, led_y, led_r);
        let lamp_color = if is_on {
            vg::Color::rgba(ar, ag, ab, if dimmed { 90 } else { 255 })
        } else {
            theme::vg_color(&pal.panel_bg, 255)
        };
        canvas.fill_path(&lamp, &vg::Paint::color(lamp_color));
    }
}
