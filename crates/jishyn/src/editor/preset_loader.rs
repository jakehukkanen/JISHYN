//! Preset directory caching, atomic commit guarding, and pre-commit async wavetable loading.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use jishyn_dsp::{FxEngineSwapQueue, Wavetable};
use nih_plug_vizia::vizia::prelude::Data;

use super::UiData;
use super::fx_picker_menu::FxOverlayMenuKind;

#[derive(Clone)]
pub(crate) struct CachedDirTree(pub Arc<crate::presets::DirectoryTree>);

impl Data for CachedDirTree {
    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Unwind-safe guard that holds both `preset_loading` and `fx_swap_queue.commit_paused`
/// across the full parameter + FX-provisioning commit sequence.
pub(crate) struct PresetLoadingGuard {
    loading_flag: Arc<AtomicBool>,
    fx_swap_queue: Arc<FxEngineSwapQueue>,
}

impl PresetLoadingGuard {
    pub(crate) fn enter(
        loading_flag: &Arc<AtomicBool>,
        fx_swap_queue: &Arc<FxEngineSwapQueue>,
    ) -> Self {
        fx_swap_queue.set_commit_paused(true);
        loading_flag.store(true, Ordering::Release);
        Self {
            loading_flag: Arc::clone(loading_flag),
            fx_swap_queue: Arc::clone(fx_swap_queue),
        }
    }
}

impl Drop for PresetLoadingGuard {
    fn drop(&mut self) {
        self.loading_flag.store(false, Ordering::Release);
        self.fx_swap_queue.set_commit_paused(false);
    }
}

impl UiData {
    pub(crate) fn refresh_presets_cache(&mut self, dir: Option<&str>) {
        let tree = crate::presets::scan_preset_tree(dir);
        let flat = crate::presets::flatten_directory_tree(&tree);
        self.cached_presets_tree = CachedDirTree(Arc::new(tree));
        self.cached_presets_flat = Arc::new(flat);
    }

    pub(crate) fn refresh_wavetables_cache(&mut self, dir: Option<&str>) {
        let tree = crate::presets::scan_wavetable_tree(dir);
        let flat = crate::presets::flatten_directory_tree(&tree);
        self.cached_wavetables_tree = CachedDirTree(Arc::new(tree));
        self.cached_wavetables_flat = Arc::new(flat);
    }

    /// Starts loading a parsed patch:
    /// - If all custom wavetables are already cached (or factory-only), commits atomically now.
    /// - If any custom `.wav` is a cache miss, keeps playing the previous preset uninterrupted
    ///   while decoding/FFTing on a background thread, then commits atomically on completion.
    pub(crate) fn begin_load_patch(
        &mut self,
        patch: crate::presets::JishynPatch,
        name: String,
        path: Option<PathBuf>,
    ) -> bool {
        let load_gen = self.mod_ui.next_preset_load_gen();
        self.mod_ui.cancel_all_wt_loads();

        let custom_paths =
            patch.resolve_custom_wavetable_paths(&self.params, &self.cached_wavetables_flat);
        let mut preloaded: [Option<(PathBuf, Arc<Wavetable>)>; 4] = [None, None, None, None];
        let mut missing: [Option<PathBuf>; 4] = [None, None, None, None];
        let mut has_missing = false;

        for osc_idx in 0..4 {
            if let Some(wt_path) = custom_paths[osc_idx].as_ref() {
                if let Some(cached) = crate::presets::lookup_wavetable_cached(wt_path) {
                    preloaded[osc_idx] = Some((wt_path.clone(), cached));
                } else {
                    missing[osc_idx] = Some(wt_path.clone());
                    has_missing = true;
                }
            }
        }

        if !has_missing {
            self.commit_loaded_patch(patch, name, path, preloaded);
            return true;
        }

        // Advance the stepping cursor immediately so rapid `<`/`>` presses advance past this
        // preset instead of restarting its async load from scratch, while keeping the header
        // display name on the currently playing preset until commit.
        self.pending_preset_cursor = path.as_ref().map(|p| (p.clone(), name.clone()));

        let mod_ui = self.mod_ui.clone();
        std::thread::spawn(move || {
            for osc_idx in 0..4 {
                if mod_ui.current_preset_load_gen() != load_gen {
                    return;
                }
                if let Some(wt_path) = missing[osc_idx].take() {
                    if let Ok(wt) = crate::presets::load_wavetable_cached(&wt_path) {
                        preloaded[osc_idx] = Some((wt_path, wt));
                    }
                }
            }
            mod_ui.queue_ready_patch(load_gen, patch, name, path, preloaded);
        });
        false
    }

    pub(crate) fn commit_loaded_patch(
        &mut self,
        patch: crate::presets::JishynPatch,
        name: String,
        path: Option<PathBuf>,
        preloaded_wts: [Option<(PathBuf, Arc<Wavetable>)>; 4],
    ) {
        let guard =
            PresetLoadingGuard::enter(&self.params.preset_loading, &self.mod_ui.fx_swap_queue);
        let prev_active_masks = self.params.fx_active_masks();
        self.macro_names = patch.apply_with_param_index(
            &self.params,
            &self.gui_context,
            &self.bank,
            self.mod_ui.param_index(),
            Some(preloaded_wts),
        );
        crate::presets::provision_changed_fx(
            &self.params,
            &self.mod_ui.fx_swap_queue,
            prev_active_masks,
        );
        let new_epoch = self
            .params
            .preset_load_epoch
            .fetch_add(1, Ordering::Release)
            + 1;
        self.mod_ui.fx_swap_queue.set_commit_epoch(new_epoch);
        drop(guard);

        self.fx_menu.kind = FxOverlayMenuKind::None;
        self.pending_preset_cursor = None;
        self.current_preset_path = path;
        self.set_preset_state(name, false);
        self.mod_ui.clear_saved_modseq_step_sync();
        self.mod_ui.capture_preset_baseline();
    }

    pub(crate) fn apply_init_patch(&mut self) {
        self.mod_ui.cancel_preset_load();
        self.mod_ui.cancel_all_wt_loads();
        let guard =
            PresetLoadingGuard::enter(&self.params.preset_loading, &self.mod_ui.fx_swap_queue);
        let prev_active_masks = self.params.fx_active_masks();
        self.macro_names = crate::presets::init_patch_with_param_index(
            &self.params,
            &self.gui_context,
            &self.bank,
            self.mod_ui.param_index(),
        );
        crate::presets::provision_changed_fx(
            &self.params,
            &self.mod_ui.fx_swap_queue,
            prev_active_masks,
        );
        let new_epoch = self
            .params
            .preset_load_epoch
            .fetch_add(1, Ordering::Release)
            + 1;
        self.mod_ui.fx_swap_queue.set_commit_epoch(new_epoch);
        drop(guard);

        self.fx_menu.kind = FxOverlayMenuKind::None;
        self.pending_preset_cursor = None;
        self.current_preset_path = None;
        self.set_preset_state("INIT".to_string(), false);
        self.mod_ui.clear_saved_modseq_step_sync();
        self.mod_ui.clear_preset_baseline();
    }

    pub(crate) fn step_preset(&mut self, dir: isize) -> bool {
        let entries = Arc::clone(&self.cached_presets_flat);
        let (cursor_path, cursor_name) = match self.pending_preset_cursor.as_ref() {
            Some((p, n)) => (Some(p.as_path()), n.as_str()),
            None => (
                self.current_preset_path.as_deref(),
                self.current_preset_name.as_str(),
            ),
        };
        if let Some((patch, name, path)) =
            crate::presets::select_next_valid_preset(&entries, cursor_path, cursor_name, dir)
        {
            return self.begin_load_patch(patch, name, Some(path));
        }
        false
    }
}
