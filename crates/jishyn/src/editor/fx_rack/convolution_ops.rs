//! Convolution IR selection, stepping, browsing, and `impulses_dir` UI event handlers
//! extracted from `editor/mod.rs` to keep the main editor model concise.

use super::super::UiData;
use jishyn_ui::fx_rack::convolution_ops::{set_ir, step_ir, toggled_folder};

pub(crate) fn pick_impulses_dir(ui: &UiData) {
    let mod_ui = ui.mod_ui.clone();
    let start_dir = crate::presets::JishynConfig::load().impulses_dir;
    std::thread::spawn(move || {
        let mut dlg = rfd::FileDialog::new();
        if let Some(dir) = start_dir.filter(|s| !s.trim().is_empty()) {
            dlg = dlg.set_directory(dir);
        }
        if let Some(folder) = dlg.pick_folder() {
            let mut cfg = crate::presets::JishynConfig::load();
            cfg.impulses_dir = Some(folder.to_string_lossy().into_owned());
            let _ = cfg.save();
            mod_ui.notify_external_sync(None);
        }
    });
}

pub(crate) fn clear_impulses_dir(ui: &mut UiData) {
    let mut cfg = crate::presets::JishynConfig::load();
    cfg.impulses_dir = None;
    cfg.folders_initialized = true;
    let _ = cfg.save();
    ui.impulses_dir_display = "(Not Set)".to_string();
    ui.mod_ui.set_expanded_ir_folder(None);
    ui.refresh_impulses_cache(None);
    ui.impulses_dir_rev = ui.impulses_dir_rev.wrapping_add(1);
}

pub(crate) fn toggle_ir_folder(ui: &mut UiData, folder: &str) {
    let cur = ui.mod_ui.expanded_ir_folder_snapshot();
    let next = toggled_folder(cur.as_deref(), folder);
    ui.mod_ui.set_expanded_ir_folder(next);
    ui.impulses_dir_rev = ui.impulses_dir_rev.wrapping_add(1);
}

pub(crate) fn open_ir_folder(ui: &mut UiData, folder: &str) {
    if ui.mod_ui.expanded_ir_folder_snapshot().as_deref() != Some(folder) {
        ui.mod_ui.set_expanded_ir_folder(Some(folder.to_string()));
        ui.impulses_dir_rev = ui.impulses_dir_rev.wrapping_add(1);
    }
}

pub(crate) fn set_conv_ir(ui: &mut UiData, bus_idx: usize, slot_idx: usize, path_str: &str) {
    set_ir(
        ui.params.as_ref(),
        &ui.mod_ui.conv_bank,
        bus_idx,
        slot_idx,
        Some(path_str),
    );
    ui.set_preset_state(ui.current_preset_name.clone(), true);
    ui.mod_val_rev = ui.mod_val_rev.wrapping_add(1);
}

pub(crate) fn clear_conv_ir(ui: &mut UiData, bus_idx: usize, slot_idx: usize) {
    set_ir(
        ui.params.as_ref(),
        &ui.mod_ui.conv_bank,
        bus_idx,
        slot_idx,
        None,
    );
    ui.set_preset_state(ui.current_preset_name.clone(), true);
    ui.mod_val_rev = ui.mod_val_rev.wrapping_add(1);
}

pub(crate) fn browse_conv_ir(ui: &UiData, bus_idx: usize, slot_idx: usize) {
    let params = ui.params.clone();
    let mod_ui = ui.mod_ui.clone();
    let start_dir = crate::presets::JishynConfig::load().impulses_dir;
    std::thread::spawn(move || {
        let mut dlg = rfd::FileDialog::new().add_filter("WAV Impulse", &["wav", "WAV"]);
        if let Some(dir) = start_dir.filter(|d| !d.trim().is_empty()) {
            dlg = dlg.set_directory(dir);
        }
        if let Some(file) = dlg.pick_file() {
            set_ir(
                params.as_ref(),
                &mod_ui.conv_bank,
                bus_idx,
                slot_idx,
                Some(&file.to_string_lossy()),
            );
            let (name, _) = crate::presets::read_persisted_preset_state(&params);
            if name != "INIT" {
                crate::presets::set_persisted_preset_state(&params, &name, true);
            }

            mod_ui.notify_external_sync(None);
        }
    });
}

pub(crate) fn step_conv_ir(ui: &mut UiData, bus_idx: usize, slot_idx: usize, delta: i32) {
    let tree = ui.mod_ui.impulses_tree_snapshot();
    let flat_entries = crate::presets::flatten_directory_tree(&tree);
    if !step_ir(
        ui.params.as_ref(),
        &ui.mod_ui.conv_bank,
        bus_idx,
        slot_idx,
        &flat_entries,
        delta,
    ) {
        return;
    }
    ui.set_preset_state(ui.current_preset_name.clone(), true);
    ui.mod_val_rev = ui.mod_val_rev.wrapping_add(1);
}
