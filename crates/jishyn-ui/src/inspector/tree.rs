//! Vizia entity-tree walker producing [`UiTreeSnapshot`] snapshots for `pluginchamber`.

use std::collections::{HashMap, HashSet};

use nih_plug::prelude::ParamPtr;
use nih_plug_vizia::vizia::backend::BackendContext;
use nih_plug_vizia::vizia::prelude::*;
use pluginchamber_inspector_protocol::{PROTOCOL_VERSION, Rect, UiNode, UiTreeSnapshot};

use crate::controls::{ArrowButton, CrossButton, ScrollDropdown};
use crate::scopes::{FxSlotVisualizer, MasterMeter, MultibandXoverDragOverlay};
use crate::shell::UiShellState;
use crate::widgets::{
    LedToggleSwitch, ParamStepPill, PitchDragBox, PitchGroupModOverlay, RatioDragBox, RotaryKnob,
};

/// Plugin-specific classification override returned by a [`CustomClassifier`] callback.
#[derive(Debug, Clone)]
pub struct CustomNodeInfo {
    pub id: Option<String>,
    pub role: &'static str,
    pub text: Option<String>,
    pub param_id: Option<String>,
    pub enabled: bool,
    pub opacity: f32,
    pub visible_override: Option<bool>,
    pub lint_ignore: bool,
    pub z_index: i32,
}

impl Default for CustomNodeInfo {
    fn default() -> Self {
        Self {
            id: None,
            role: "panel",
            text: None,
            param_id: None,
            enabled: true,
            opacity: 1.0,
            visible_override: None,
            lint_ignore: false,
            z_index: 0,
        }
    }
}

pub type CustomClassifier<'a> = &'a dyn Fn(&EventContext<'_>, Entity) -> Option<CustomNodeInfo>;

#[inline]
fn intersect_bbox(a: BoundingBox, b: BoundingBox) -> BoundingBox {
    let x1 = a.left().max(b.left());
    let y1 = a.top().max(b.top());
    let x2 = a.right().min(b.right());
    let y2 = a.bottom().min(b.bottom());
    if x2 > x1 && y2 > y1 {
        BoundingBox::from_min_max(x1, y1, x2, y2)
    } else {
        BoundingBox::default()
    }
}

#[inline]
fn bbox_has_area(b: BoundingBox) -> bool {
    b.w > 0.5 && b.h > 0.5
}

#[inline]
fn to_rect(b: BoundingBox) -> Rect {
    Rect::new(b.x, b.y, b.w, b.h)
}

#[inline]
fn to_logical_rect(b: BoundingBox, scale: f32) -> Rect {
    Rect::new(b.x / scale, b.y / scale, b.w / scale, b.h / scale)
}

#[inline]
fn is_interactive_role(role: &str) -> bool {
    matches!(
        role,
        "knob" | "button" | "slider" | "dropdown" | "toggle" | "checkbox" | "input" | "tab"
    )
}

struct WalkItem {
    entity: Entity,
    parent: Option<Entity>,
    bounds: BoundingBox,
    clip: BoundingBox,
}

fn collect_tree_dfs(
    ecx: &mut EventContext<'_>,
    entity: Entity,
    parent: Option<Entity>,
    parent_clip: BoundingBox,
    out: &mut Vec<WalkItem>,
) {
    let (bounds, next_clip, children) = ecx.with_current(entity, |c| {
        let b = c.bounds();
        let clip_here = c.clip_region();
        let next_clip = intersect_bbox(parent_clip, clip_here);
        let mut kids = Vec::new();
        let mut i = 0usize;
        while let Some(ch) = c.nth_child(i) {
            kids.push(ch);
            i += 1;
        }
        (b, next_clip, kids)
    });

    out.push(WalkItem {
        entity,
        parent,
        bounds,
        clip: parent_clip,
    });

    for child in children {
        collect_tree_dfs(ecx, child, Some(entity), next_clip, out);
    }
}

/// Walks Vizia's live entity tree and produces a [`UiTreeSnapshot`] suitable for `pluginchamber`.
pub fn dump_vizia_tree(
    cx: &mut Context,
    plugin_id: &str,
    parent_window_id: u32,
    param_ids: &HashMap<ParamPtr, String>,
    classifier: CustomClassifier<'_>,
    extra_nodes: Vec<UiNode>,
) -> UiTreeSnapshot {
    let tooltip_visible = cx.data::<UiShellState>().is_some_and(|s| s.tooltip.visible);

    // Pass 1: collect DFS tree structure + physical bounds + propagated clip regions.
    let (scale, root_bounds, items) = {
        let mut ecx = EventContext::new(cx);
        let scale = ecx.scale_factor().max(0.01);
        let root_bounds = ecx.with_current(Entity::root(), |c| c.bounds());
        let mut items = Vec::with_capacity(512);
        collect_tree_dfs(&mut ecx, Entity::root(), None, root_bounds, &mut items);
        (scale, root_bounds, items)
    };

    // Pass 2: snapshot public `Style::name`, `Style::hidden`, and `Style::role` metadata via `BackendContext`.
    let (names, hidden_set, access_roles) = {
        let mut bcx = BackendContext::new(cx);
        let style = bcx.style();
        let mut names = HashMap::new();
        let mut hidden_set = HashSet::new();
        let mut access_roles = HashMap::new();
        for item in &items {
            if let Some(name) = style.name.get(item.entity) {
                if !name.is_empty() {
                    names.insert(item.entity, name.clone());
                }
            }
            if style.hidden.get(item.entity).copied().unwrap_or(false) {
                hidden_set.insert(item.entity);
            }
            if let Some(role) = style.role.get(item.entity) {
                access_roles.insert(item.entity, *role);
            }
        }
        (names, hidden_set, access_roles)
    };

    // Pass 3: classify each entity using `EventContext::get_view::<V>()` and build `UiNode`s.
    let mut nodes = Vec::with_capacity(items.len() + extra_nodes.len());
    let mut entity_node_id: HashMap<Entity, String> = HashMap::with_capacity(items.len());
    let mut entity_role: HashMap<Entity, &'static str> = HashMap::with_capacity(items.len());
    let mut entity_visible: HashMap<Entity, bool> = HashMap::with_capacity(items.len());
    let mut entity_lint_ignore: HashMap<Entity, bool> = HashMap::with_capacity(items.len());
    let mut used_ids: HashSet<String> = HashSet::with_capacity(items.len());

    {
        let mut ecx = EventContext::new(cx);
        for (seq, item) in items.iter().enumerate() {
            let entity = item.entity;
            let parent_visible = item
                .parent
                .and_then(|p| entity_visible.get(&p).copied())
                .unwrap_or(true);
            let parent_role = item
                .parent
                .and_then(|p| entity_role.get(&p).copied())
                .unwrap_or("panel");
            let parent_lint_ignore = item
                .parent
                .and_then(|p| entity_lint_ignore.get(&p).copied())
                .unwrap_or(false);
            let parent_id = item.parent.and_then(|p| entity_node_id.get(&p).cloned());

            let name_opt = names.get(&entity).cloned();
            let is_hidden = hidden_set.contains(&entity);
            let access_role = access_roles.get(&entity).copied();

            let (
                mut id_candidate,
                role,
                param_id,
                text,
                enabled,
                opacity,
                visible_override,
                mut lint_ignore,
                z_index,
            ) = ecx.with_current(entity, |c| {
                let disabled = c.is_disabled();
                if let Some(custom) = classifier(c, entity) {
                    return (
                        custom.id,
                        custom.role,
                        custom.param_id,
                        custom.text,
                        custom.enabled && !disabled,
                        custom.opacity,
                        custom.visible_override,
                        custom.lint_ignore,
                        custom.z_index,
                    );
                }

                if let Some(knob) = c.get_view::<RotaryKnob>() {
                    let pid = knob
                        .inspector_param_ptr()
                        .and_then(|ptr| param_ids.get(&ptr).cloned());
                    let en = knob.inspector_enabled() && !disabled;
                    let op = if en { 1.0 } else { 0.38 };
                    return (
                        pid.clone(),
                        "knob",
                        pid,
                        Some(knob.inspector_text()),
                        en,
                        op,
                        None,
                        false,
                        0,
                    );
                }
                if let Some(sw) = c.get_view::<LedToggleSwitch>() {
                    let pid = param_ids.get(&sw.inspector_param_ptr()).cloned();
                    let txt = sw.inspector_text();
                    return (
                        pid.clone(),
                        "toggle",
                        pid,
                        (!txt.is_empty()).then_some(txt),
                        !disabled,
                        1.0,
                        None,
                        false,
                        0,
                    );
                }
                if let Some(pill) = c.get_view::<ParamStepPill>() {
                    let pid = param_ids.get(&pill.inspector_param_ptr()).cloned();
                    return (
                        pid.clone(),
                        "slider",
                        pid,
                        Some(pill.inspector_text()),
                        !disabled,
                        1.0,
                        None,
                        false,
                        0,
                    );
                }
                if let Some(pbox) = c.get_view::<PitchDragBox>() {
                    let pid = param_ids.get(&pbox.inspector_param_ptr()).cloned();
                    return (
                        None,
                        "slider",
                        pid,
                        Some(pbox.inspector_text()),
                        !disabled,
                        1.0,
                        None,
                        false,
                        0,
                    );
                }
                if let Some(rbox) = c.get_view::<RatioDragBox>() {
                    let pid = param_ids.get(&rbox.inspector_param_ptr()).cloned();
                    return (
                        pid.clone(),
                        "slider",
                        pid,
                        Some(rbox.inspector_text()),
                        !disabled,
                        1.0,
                        None,
                        false,
                        0,
                    );
                }
                if c.get_view::<ScrollDropdown>().is_some() {
                    return (
                        name_opt.clone(),
                        "dropdown",
                        None,
                        None,
                        !disabled,
                        1.0,
                        None,
                        false,
                        0,
                    );
                }
                if c.get_view::<Dropdown>().is_some() {
                    let role = if parent_role == "dropdown" {
                        "panel"
                    } else {
                        "dropdown"
                    };
                    return (
                        name_opt.clone(),
                        role,
                        None,
                        None,
                        !disabled,
                        1.0,
                        None,
                        parent_role == "dropdown",
                        0,
                    );
                }
                if access_role == Some(Role::Dialog) {
                    let open = c.data::<PopupData>().is_some_and(|pd| pd.is_open);
                    return (
                        None,
                        "popover",
                        None,
                        None,
                        open,
                        1.0,
                        Some(open),
                        true,
                        100,
                    );
                }
                if c.get_view::<Button>().is_some()
                    || c.get_view::<ArrowButton>().is_some()
                    || c.get_view::<CrossButton>().is_some()
                {
                    return (
                        name_opt.clone(),
                        "button",
                        None,
                        name_opt.clone(),
                        !disabled,
                        1.0,
                        None,
                        false,
                        0,
                    );
                }
                if access_role == Some(Role::TextField) {
                    return (
                        name_opt.clone(),
                        "input",
                        None,
                        name_opt.clone(),
                        !disabled,
                        1.0,
                        None,
                        false,
                        0,
                    );
                }
                if c.get_view::<MasterMeter>().is_some()
                    || c.get_view::<FxSlotVisualizer>().is_some()
                {
                    return (
                        name_opt.clone(),
                        "canvas",
                        None,
                        None,
                        !disabled,
                        1.0,
                        None,
                        false,
                        0,
                    );
                }
                if c.get_view::<PitchGroupModOverlay>().is_some()
                    || c.get_view::<MultibandXoverDragOverlay>().is_some()
                {
                    return (None, "overlay", None, None, true, 1.0, None, true, 1);
                }
                if name_opt.as_deref() == Some("tooltip") {
                    return (
                        name_opt.clone(),
                        "tooltip",
                        None,
                        None,
                        true,
                        1.0,
                        Some(tooltip_visible),
                        true,
                        300,
                    );
                }
                if c.get_view::<Label>().is_some() {
                    // Labels nested inside interactive controls (e.g., toggle/button/pill) share
                    // their parent's box and should not trigger sibling-overlap lints.
                    let ignore = is_interactive_role(parent_role)
                        || parent_lint_ignore
                        || (!tooltip_visible && name_opt.as_deref() == Some("knob-tooltip-text"));
                    return (
                        None,
                        "label",
                        None,
                        name_opt.clone(),
                        !disabled,
                        1.0,
                        None,
                        ignore,
                        0,
                    );
                }

                (
                    name_opt.clone(),
                    "panel",
                    None,
                    None,
                    !disabled,
                    1.0,
                    None,
                    parent_lint_ignore,
                    0,
                )
            });

            if parent_lint_ignore {
                lint_ignore = true;
            }

            let in_clip =
                bbox_has_area(item.bounds) && bbox_has_area(intersect_bbox(item.bounds, item.clip));
            let visible = match visible_override {
                Some(v) => parent_visible && v && bbox_has_area(item.bounds),
                None => parent_visible && !is_hidden && in_clip,
            };

            let id = if entity == Entity::root() {
                "root".to_string()
            } else {
                let base = id_candidate
                    .take()
                    .filter(|s| !s.is_empty() && !s.contains(' ') && s.len() <= 64)
                    .unwrap_or_else(|| format!("e_{seq}"));
                if used_ids.insert(base.clone()) {
                    base
                } else {
                    let unique = format!("{base}_{seq}");
                    used_ids.insert(unique.clone());
                    unique
                }
            };

            entity_node_id.insert(entity, id.clone());
            entity_role.insert(entity, role);
            entity_visible.insert(entity, visible);
            entity_lint_ignore.insert(entity, lint_ignore);

            // Auto-sized containers without children can report `f32::MAX` extents; report only the
            // visible (clipped) portion and keep them out of geometric lint checks.
            let degenerate = !(item.bounds.w.is_finite() && item.bounds.h.is_finite())
                || item.bounds.w > 1.0e5
                || item.bounds.h > 1.0e5;
            let report_bounds = if degenerate {
                intersect_bbox(item.bounds, item.clip)
            } else {
                item.bounds
            };
            nodes.push(UiNode {
                id,
                parent_id,
                role: role.to_string(),
                param_id,
                text,
                bounds_physical: to_rect(report_bounds),
                bounds_logical: to_logical_rect(report_bounds, scale),
                text_bounds_physical: None,
                visible,
                enabled,
                opacity,
                lint_ignore: lint_ignore || (degenerate && !is_interactive_role(role)),
                z_index,
            });
        }
    }

    nodes.extend(extra_nodes);

    UiTreeSnapshot {
        protocol_version: PROTOCOL_VERSION,
        plugin_id: plugin_id.to_string(),
        parent_window_id,
        scale_factor: scale as f64,
        window_size_physical: [
            root_bounds.w.round().max(0.0) as u32,
            root_bounds.h.round().max(0.0) as u32,
        ],
        window_size_logical: [root_bounds.w / scale, root_bounds.h / scale],
        nodes,
    }
}
