//! Convolution slot operations. The editor owns file dialogs and preset dirty tracking.
use super::{FxRackParams, params::conv_slot_key};
use crate::controls::DirectoryFileEntry;
use jishyn_dsp::{ConvolutionBank, NUM_FX_SLOTS};

pub fn set_ir(
    params: &impl FxRackParams,
    bank: &ConvolutionBank,
    bus: usize,
    slot: usize,
    path: Option<&str>,
) {
    let key = conv_slot_key(bus, slot);
    if let Ok(mut paths) = params.fx_conv_ir_paths().lock() {
        if let Some(value) = path.filter(|s| !s.trim().is_empty()) {
            paths.insert(key, value.to_owned());
        } else {
            paths.remove(&key);
        }
    }
    if path.is_none() {
        bank.set_slot_impulse(bus * NUM_FX_SLOTS + slot, None);
    }
    bank.request_sync();
}

pub fn step_ir(
    params: &impl FxRackParams,
    bank: &ConvolutionBank,
    bus: usize,
    slot: usize,
    entries: &[DirectoryFileEntry],
    delta: i32,
) -> bool {
    if entries.is_empty() {
        return false;
    }
    let key = conv_slot_key(bus, slot);
    let current = params
        .fx_conv_ir_paths()
        .lock()
        .ok()
        .and_then(|g| g.get(&key).cloned());
    let index = current
        .as_deref()
        .and_then(|p| entries.iter().position(|e| e.path.to_string_lossy() == p));
    let next = match index {
        Some(i) => (i as isize + delta as isize).rem_euclid(entries.len() as isize) as usize,
        None if delta >= 0 => 0,
        None => entries.len() - 1,
    };
    set_ir(
        params,
        bank,
        bus,
        slot,
        Some(&entries[next].path.to_string_lossy()),
    );
    true
}

pub fn toggled_folder(current: Option<&str>, folder: &str) -> Option<String> {
    if current == Some(folder) {
        folder.rsplit_once('/').map(|(p, _)| p.to_owned())
    } else {
        Some(folder.to_owned())
    }
}
