//! `JISHYN`-specific Tier 1 UI Inspector classifier and `ModUiState::drop_rects` exporter.
//!
//! Compiled only under `#[cfg(feature = "ui-inspector")]`.

use std::collections::HashMap;

use jishyn_dsp::mod_matrix::{ModDestination, ModMatrixSource};
use jishyn_ui::inspector::{CustomNodeInfo, dump_vizia_tree};
use nih_plug::prelude::{ClapPlugin, ParamPtr, Params};
use nih_plug_vizia::vizia::prelude::*;
use pluginchamber_inspector_protocol::{Rect, UiNode, UiTreeSnapshot};

use super::filter_panel::FilterResponseScope;
use super::fx_drag_overlay::FxDragOverlay;
use super::mod_bar::{FrameSyncView, ModUiState};
use super::mod_pill::ModSourcePill;
use super::scope::WavetableScope;
use crate::{JishynPlugin, JishynPluginParams};

/// Maps a [`ModMatrixSource`] to its stable lowercase Tier 1 selector slug (e.g., `modseq1`).
pub(crate) fn mod_source_slug(src: ModMatrixSource) -> &'static str {
    match src {
        ModMatrixSource::None => "none",
        ModMatrixSource::Env1 => "env1",
        ModMatrixSource::Env2 => "env2",
        ModMatrixSource::Env3 => "env3",
        ModMatrixSource::Env4 => "env4",
        ModMatrixSource::Env5 => "env5",
        ModMatrixSource::Env6 => "env6",
        ModMatrixSource::Env7 => "env7",
        ModMatrixSource::Env8 => "env8",
        ModMatrixSource::ModSeq1 => "modseq1",
        ModMatrixSource::ModSeq2 => "modseq2",
        ModMatrixSource::ModSeq3 => "modseq3",
        ModMatrixSource::ModSeq4 => "modseq4",
        ModMatrixSource::ModSeq5 => "modseq5",
        ModMatrixSource::ModSeq6 => "modseq6",
        ModMatrixSource::ModSeq7 => "modseq7",
        ModMatrixSource::ModSeq8 => "modseq8",
        ModMatrixSource::Noise => "noise",
        ModMatrixSource::Osc1 => "osc1",
        ModMatrixSource::Osc2 => "osc2",
        ModMatrixSource::Osc3 => "osc3",
        ModMatrixSource::Osc4 => "osc4",
        ModMatrixSource::Velocity => "vel",
        ModMatrixSource::Keytrack => "key",
        ModMatrixSource::ModWheel => "mw",
        ModMatrixSource::Aftertouch => "at",
        ModMatrixSource::Slide => "slide",
        ModMatrixSource::Macro1 => "macro1",
        ModMatrixSource::Macro2 => "macro2",
        ModMatrixSource::Macro3 => "macro3",
        ModMatrixSource::Macro4 => "macro4",
        ModMatrixSource::Macro5 => "macro5",
        ModMatrixSource::Macro6 => "macro6",
        ModMatrixSource::Macro7 => "macro7",
        ModMatrixSource::Macro8 => "macro8",
    }
}

/// Maps a [`ModDestination`] to a stable lowercase identifier slug for `mod_dst:*` nodes.
pub(crate) fn mod_dest_slug(dest: ModDestination) -> String {
    match dest {
        ModDestination::FxSlotParam { bus, slot, param } => {
            format!("fx_b{}_s{}_p{}", bus + 1, slot + 1, param + 1)
        }
        other => {
            let mut slug = String::with_capacity(24);
            for ch in format!("{other:?}").chars() {
                if ch.is_ascii_alphanumeric() {
                    slug.push(ch.to_ascii_lowercase());
                } else if !slug.ends_with('_') {
                    slug.push('_');
                }
            }
            slug.trim_matches('_').to_string()
        }
    }
}

/// Builds a one-time `ParamPtr -> String` lookup map from `JishynPluginParams::param_map()`.
pub(crate) fn build_param_id_map(params: &JishynPluginParams) -> HashMap<ParamPtr, String> {
    params
        .param_map()
        .into_iter()
        .map(|(id, ptr, _)| (ptr, id))
        .collect()
}

/// Walks `JISHYN`'s live Vizia entity tree and appends active `ModUiState::drop_rects` targets.
pub(crate) fn dump_jishyn_tree(
    cx: &mut Context,
    mod_ui: &ModUiState,
    parent_window_id: u32,
    param_ids: &HashMap<ParamPtr, String>,
) -> UiTreeSnapshot {
    let scale = cx.scale_factor().max(0.01);
    let drop_rects = mod_ui.active_drop_rects();
    let extra_nodes: Vec<UiNode> = drop_rects
        .into_iter()
        .map(|(dest, (x, y, w, h))| UiNode {
            id: format!("mod_dst:{}", mod_dest_slug(dest)),
            parent_id: Some("root".to_string()),
            role: "overlay".to_string(),
            param_id: None,
            text: Some({
                let (slots, _, count) = mod_ui.slots_for_dest(dest);
                let mut label = format!("{dest:?}");
                for slot in &slots[..count] {
                    label.push(' ');
                    label.push_str(mod_source_slug(slot.source));
                }
                label
            }),
            bounds_physical: Rect::new(x, y, w, h),
            bounds_logical: Rect::new(x / scale, y / scale, w / scale, h / scale),
            text_bounds_physical: None,
            visible: true,
            enabled: true,
            opacity: 1.0,
            lint_ignore: true,
            z_index: 50,
        })
        .collect();

    let params = mod_ui.params.clone();
    let fx_drag_active = mod_ui.fx_drag.is_active();
    let classifier = move |ecx: &EventContext<'_>, _entity: Entity| -> Option<CustomNodeInfo> {
        if let Some(pill) = ecx.get_view::<ModSourcePill>() {
            let src = pill.inspector_source();
            return Some(CustomNodeInfo {
                id: Some(format!("mod_src:{}", mod_source_slug(src))),
                role: "button",
                text: Some(src.short_label().to_string()),
                param_id: None,
                enabled: true,
                opacity: 1.0,
                visible_override: None,
                lint_ignore: false,
                z_index: 0,
            });
        }
        if let Some(scope) = ecx.get_view::<WavetableScope>() {
            let idx = scope.inspector_osc_idx();
            let en = params.oscs.get(idx).is_some_and(|o| o.enabled.value());
            return Some(CustomNodeInfo {
                id: Some(format!("osc{}_scope", idx + 1)),
                role: "canvas",
                text: None,
                param_id: None,
                enabled: en,
                opacity: if en { 1.0 } else { 0.45 },
                visible_override: None,
                lint_ignore: false,
                z_index: 0,
            });
        }
        if let Some(fscope) = ecx.get_view::<FilterResponseScope>() {
            let idx = fscope.inspector_filter_idx();
            let en = params.filters.get(idx).is_some_and(|f| f.enabled.value());
            return Some(CustomNodeInfo {
                id: Some(format!("filter{}_scope", idx + 1)),
                role: "canvas",
                text: None,
                param_id: None,
                enabled: en,
                opacity: if en { 1.0 } else { 0.45 },
                visible_override: None,
                lint_ignore: false,
                z_index: 0,
            });
        }
        if ecx.get_view::<FxDragOverlay>().is_some() {
            return Some(CustomNodeInfo {
                id: Some("fx_drag_overlay".to_string()),
                role: "overlay",
                text: None,
                param_id: None,
                enabled: fx_drag_active,
                opacity: 1.0,
                visible_override: Some(fx_drag_active),
                lint_ignore: true,
                z_index: 200,
            });
        }
        if ecx.get_view::<FrameSyncView>().is_some() {
            return Some(CustomNodeInfo {
                id: Some("frame_sync".to_string()),
                role: "overlay",
                text: None,
                param_id: None,
                enabled: false,
                opacity: 0.0,
                visible_override: Some(false),
                lint_ignore: true,
                z_index: 0,
            });
        }
        None
    };

    dump_vizia_tree(
        cx,
        JishynPlugin::CLAP_ID,
        parent_window_id,
        param_ids,
        &classifier,
        extra_nodes,
    )
}
