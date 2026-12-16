//! Convolution IR selection, stepping, browsing, and `impulses_dir` UI event handlers
//! extracted from `editor/mod.rs` to keep the main editor model concise.

use super::super::UiData;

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
    let next = if cur.as_deref() == Some(folder) {
        folder.rsplit_once('/').map(|(p, _)| p.to_string())
    } else {
        Some(folder.to_string())
    };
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
    let key = crate::conv_slot_key(bus_idx, slot_idx);
    if let Ok(mut guard) = ui.params.fx_conv_ir_paths.lock() {
        if path_str.trim().is_empty() {
            guard.remove(&key);
        } else {
            guard.insert(key, path_str.to_string());
        }
    }
    ui.mod_ui.conv_bank.request_sync();
    ui.set_preset_state(ui.current_preset_name.clone(), true);
    ui.mod_val_rev = ui.mod_val_rev.wrapping_add(1);
}

pub(crate) fn clear_conv_ir(ui: &mut UiData, bus_idx: usize, slot_idx: usize) {
    let key = crate::conv_slot_key(bus_idx, slot_idx);
    if let Ok(mut guard) = ui.params.fx_conv_ir_paths.lock() {
        guard.remove(&key);
    }
    let flat = bus_idx * jishyn_dsp::NUM_FX_SLOTS + slot_idx;
    ui.mod_ui.conv_bank.set_slot_impulse(flat, None);
    ui.mod_ui.conv_bank.request_sync();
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
            let key = crate::conv_slot_key(bus_idx, slot_idx);
            if let Ok(mut guard) = params.fx_conv_ir_paths.lock() {
                guard.insert(key, file.to_string_lossy().into_owned());
            }
            let (name, _) = crate::presets::read_persisted_preset_state(&params);
            if name != "INIT" {
                crate::presets::set_persisted_preset_state(&params, &name, true);
            }
            mod_ui.conv_bank.request_sync();
            mod_ui.notify_external_sync(None);
        }
    });
}

pub(crate) fn step_conv_ir(ui: &mut UiData, bus_idx: usize, slot_idx: usize, delta: i32) {
    let tree = ui.mod_ui.impulses_tree_snapshot();
    let flat_entries = crate::presets::flatten_directory_tree(&tree);
    if flat_entries.is_empty() {
        return;
    }
    let key = crate::conv_slot_key(bus_idx, slot_idx);
    let cur_path = ui
        .params
        .fx_conv_ir_paths
        .lock()
        .ok()
        .and_then(|g| g.get(&key).cloned());
    let cur_idx = cur_path.as_deref().and_then(|p| {
        flat_entries
            .iter()
            .position(|e| e.path.to_string_lossy() == p)
    });
    let len = flat_entries.len() as isize;
    let next_idx = match cur_idx {
        Some(idx) => (idx as isize + delta as isize).rem_euclid(len) as usize,
        None if delta >= 0 => 0,
        None => (len - 1) as usize,
    };
    let next_path = flat_entries[next_idx].path.to_string_lossy().into_owned();
    if let Ok(mut guard) = ui.params.fx_conv_ir_paths.lock() {
        guard.insert(key, next_path);
    }
    ui.mod_ui.conv_bank.request_sync();
    ui.set_preset_state(ui.current_preset_name.clone(), true);
    ui.mod_val_rev = ui.mod_val_rev.wrapping_add(1);
}
