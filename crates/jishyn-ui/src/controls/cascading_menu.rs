//! Cascading dropdowns with a local open path and independently scrolling panes.

use std::sync::Arc;

use nih_plug_vizia::vizia::prelude::*;

use super::bold_label;
use super::dropdowns::{PopupScrollCapture, build_cascade_pane};
use super::icon_buttons::{ArrowDir, VectorArrow};

#[derive(Clone)]
pub enum CascadeEntry<T> {
    Leaf { label: String, value: T },
    Category { label: String, children: Vec<Self> },
}

#[derive(Default, Lens)]
struct CascadingPathState {
    open_path: Vec<usize>,
}

#[derive(Clone, Copy)]
enum PathEvent {
    OpenAt { depth: usize, idx: usize },
    ToggleAt { depth: usize, idx: usize },
    Truncate(usize),
    Reset,
}

impl Model for CascadingPathState {
    fn event(&mut self, _cx: &mut EventContext, event: &mut Event) {
        event.map(|ev, meta| {
            let path = &mut self.open_path;
            match *ev {
                PathEvent::Reset => path.clear(),
                PathEvent::Truncate(depth) => path.truncate(depth),
                PathEvent::OpenAt { depth, idx } | PathEvent::ToggleAt { depth, idx } => {
                    let close =
                        matches!(ev, PathEvent::ToggleAt { .. }) && path.get(depth) == Some(&idx);
                    path.truncate(depth);
                    if !close && depth == path.len() {
                        path.push(idx);
                    }
                }
            }
            meta.consume();
        });
    }
}

type CascadeSelect<T> = Arc<dyn Fn(&mut EventContext, T) + Send + Sync>;

fn cascade_level<T: Clone + Send + Sync + 'static>(
    cx: &mut Context,
    mut entries: Vec<CascadeEntry<T>>,
    depth: usize,
    select: CascadeSelect<T>,
) {
    let class = if depth == 0 {
        "dropdown-cascade-pane-compact"
    } else {
        "dropdown-cascade-subpane-compact"
    };
    let mut branches = Vec::new();
    for entry in &mut entries {
        branches.push(match entry {
            CascadeEntry::Category { children, .. } => Some(std::mem::take(children)),
            _ => None,
        });
    }
    let choose = select.clone();
    build_cascade_pane(cx, entries.len(), class, move |cx| {
        for (idx, entry) in entries.into_iter().enumerate() {
            match entry {
                CascadeEntry::Leaf { label, value } => {
                    let choose = choose.clone();
                    bold_label(cx, &label, "dropdown-item")
                        .on_hover(move |cx| cx.emit(PathEvent::Truncate(depth)))
                        .on_press(move |cx| {
                            cx.emit(PathEvent::Reset);
                            cx.emit(PopupEvent::Close);
                            choose(cx, value.clone());
                        });
                }
                CascadeEntry::Category { label, .. } => {
                    HStack::new(cx, move |cx| {
                        bold_label(cx, &label, "dropdown-folder")
                            .width(Stretch(1.))
                            .height(Auto)
                            .hoverable(false);
                        VectorArrow::caret(cx, ArrowDir::Right, "dropdown-folder")
                            .width(Pixels(10.))
                            .height(Stretch(1.));
                    })
                    .col_between(Pixels(crate::tokens::SPACE_SM))
                    .class("dropdown-folder")
                    .toggle_class(
                        "dropdown-folder-open",
                        CascadingPathState::open_path
                            .map(move |path| path.get(depth) == Some(&idx)),
                    )
                    .on_hover(move |cx| cx.emit(PathEvent::OpenAt { depth, idx }))
                    .on_press(move |cx| cx.emit(PathEvent::ToggleAt { depth, idx }));
                }
            }
        }
    });
    // Rebuild only the next pane so scrolling and hover on its parent survive.
    if branches.iter().any(Option::is_some) {
        Binding::new(
            cx,
            CascadingPathState::open_path.map(move |path| path.get(depth).copied()),
            move |cx, lens| {
                if let Some(idx) = lens.get(cx) {
                    if let Some(Some(children)) = branches.get(idx) {
                        cascade_level(cx, children.clone(), depth + 1, select.clone());
                    }
                }
            },
        );
    }
}

pub fn build_cascading_menu_dropdown<T: Clone + Send + Sync + 'static>(
    cx: &mut Context,
    trigger: impl Fn(&mut Context) + Send + Sync + 'static,
    tree: impl Fn() -> Vec<CascadeEntry<T>> + Send + Sync + 'static,
    select: impl Fn(&mut EventContext, T) + Send + Sync + 'static,
) -> Handle<'_, VStack> {
    let select: CascadeSelect<T> = Arc::new(select);
    VStack::new(cx, move |cx| {
        CascadingPathState::default().build(cx);
        Dropdown::new(
            cx,
            move |cx| {
                HStack::new(cx, |cx| trigger(cx))
                    .width(Stretch(1.))
                    .height(Stretch(1.))
                    .overflow(Overflow::Hidden)
                    .on_press_down(|cx| cx.emit(PathEvent::Reset))
            },
            move |cx| {
                PopupScrollCapture::new(cx, |cx| {
                    HStack::new(cx, |cx| cascade_level(cx, tree(), 0, select.clone()))
                        .class("dropdown-cascade")
                        .class("dropdown-cascade-wide")
                        .on_geo_changed(|cx, _| {
                            let bounds = cx.bounds();
                            let window = cx.with_current(Entity::root(), |cx| cx.bounds());
                            let overflow = (bounds.right() - window.right())
                                / cx.scale_factor().max(0.01)
                                + crate::tokens::SPACE_SM;
                            cx.set_translate((Pixels(-overflow.max(0.)), Pixels(0.)));
                        });
                })
                .width(Auto);
            },
        )
        .width(Stretch(1.))
        .height(Stretch(1.));
    })
    .height(Pixels(crate::tokens::CONTROL_H))
    .top(Stretch(1.))
    .bottom(Stretch(1.))
}
