//! Standalone `J-Convolution` Vizia editor built directly on `jishyn-ui` shared FX Unit views.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use jishyn_dsp::FxType;
use jishyn_dsp::fx::convolution::ConvolutionBank;
use jishyn_dsp::mod_matrix::{FX_SCOPE_LEN, FxScopeRing};
use jishyn_ui::controls::{DirectoryFileEntry, DirectoryFolder, DirectoryTree};
use jishyn_ui::fx_units::{
    ConvolutionIrHost, ConvolutionUnitParams, FxSubTabHost, StandaloneFxConfig,
    StandaloneFxHeaderSpec, StandaloneFxUiData, build_convolution_fx_unit_body,
    build_standalone_fx_shell, create_standalone_fx_editor, standalone_default_state,
};
use jishyn_ui::scopes::FxSlotScopeSnapshot;
use jishyn_ui::shell::UiKitEvent;
use jishyn_ui::theme::ThemePalette;
use jishyn_ui::tokens;
use nih_plug::prelude::{BoolParam, Editor, FloatParam, GuiContext};
use nih_plug_vizia::ViziaState;
use nih_plug_vizia::vizia::prelude::*;

use crate::JConvolutionParams;

const HEADER_SPEC: StandaloneFxHeaderSpec = StandaloneFxHeaderSpec {
    header_title: "J-CONVOLUTION",
    card_title: "CONVOLUTION",
    fx_type: FxType::Convolution,
};

pub fn convolution_window_size() -> (u32, u32) {
    tokens::standalone_fx_window_size(FxType::Convolution)
}

pub fn default_state() -> Arc<ViziaState> {
    standalone_default_state(FxType::Convolution)
}

struct StandaloneSubTabHost {
    is_eq: AtomicBool,
}

impl FxSubTabHost for StandaloneSubTabHost {
    fn is_subtab(&self) -> bool {
        self.is_eq.load(Ordering::Relaxed)
    }
    fn set_subtab(&self, subtab: bool) {
        self.is_eq.store(subtab, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy)]
struct StandaloneConvolutionParams;

impl ConvolutionUnitParams<JConvolutionParams> for StandaloneConvolutionParams {
    fn enabled<'a>(&self, p: &'a JConvolutionParams) -> &'a BoolParam {
        &p.enabled
    }
    fn reverse<'a>(&self, p: &'a JConvolutionParams) -> &'a BoolParam {
        &p.reverse
    }
    fn normalize<'a>(&self, p: &'a JConvolutionParams) -> &'a BoolParam {
        &p.normalize
    }
    fn param<'a>(&self, p: &'a JConvolutionParams, idx: usize) -> &'a FloatParam {
        match idx {
            0 => &p.size,
            1 => &p.decay,
            2 => &p.pre_delay,
            3 => &p.mix,
            4 => &p.low_cut,
            5 => &p.high_cut,
            6 => &p.width,
            _ => &p.ir_gain,
        }
    }
}

fn scan_wav_tree(dir: Option<&str>) -> DirectoryTree {
    let Some(root_str) = dir.filter(|s| !s.trim().is_empty()) else {
        return DirectoryTree::default();
    };
    let root = Path::new(root_str);
    let (root_files, folders) = collect_wav_entries(root, root, 0);
    DirectoryTree {
        root_files,
        folders,
    }
}

fn collect_wav_entries(
    root: &Path,
    dir: &Path,
    depth: usize,
) -> (Vec<DirectoryFileEntry>, Vec<DirectoryFolder>) {
    if depth > 8 {
        return (Vec::new(), Vec::new());
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return (Vec::new(), Vec::new());
    };
    let mut files = Vec::new();
    let mut subdirs = Vec::new();
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        if p.file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.starts_with('.'))
        {
            continue;
        }
        if p.is_dir() {
            subdirs.push(p);
        } else if p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        {
            let name = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Impulse")
                .to_string();
            files.push(DirectoryFileEntry { name, path: p });
        }
    }
    files.sort_by_key(|a| a.name.to_lowercase());
    subdirs.sort_by(|a, b| {
        a.file_name()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .cmp(&b.file_name().unwrap_or_default().to_ascii_lowercase())
    });

    let mut folders = Vec::new();
    for sub in subdirs {
        let (sub_files, sub_folders) = collect_wav_entries(root, &sub, depth + 1);
        if sub_files.is_empty() && sub_folders.is_empty() {
            continue;
        }
        let name = sub
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Folder")
            .to_string();
        let rel_path = sub
            .strip_prefix(root)
            .unwrap_or(&sub)
            .to_string_lossy()
            .replace('\\', "/");
        folders.push(DirectoryFolder {
            name,
            rel_path,
            files: sub_files,
            subfolders: sub_folders,
        });
    }
    (files, folders)
}

fn flatten_tree(tree: &DirectoryTree) -> Vec<DirectoryFileEntry> {
    fn walk_folder(folder: &DirectoryFolder, out: &mut Vec<DirectoryFileEntry>) {
        out.extend(folder.files.iter().cloned());
        for sub in &folder.subfolders {
            walk_folder(sub, out);
        }
    }
    let mut out = tree.root_files.clone();
    for f in &tree.folders {
        walk_folder(f, &mut out);
    }
    out
}

struct StandaloneConvolutionIrHost {
    params: Arc<JConvolutionParams>,
    conv_bank: Arc<ConvolutionBank>,
    expanded: Mutex<Option<String>>,
    tree: Mutex<DirectoryTree>,
}

impl StandaloneConvolutionIrHost {
    fn new(params: Arc<JConvolutionParams>, conv_bank: Arc<ConvolutionBank>) -> Self {
        let dir = StandaloneFxConfig::load().effective_impulses_dir();
        let tree = scan_wav_tree(dir.as_deref());
        Self {
            params,
            conv_bank,
            expanded: Mutex::new(None),
            tree: Mutex::new(tree),
        }
    }
}

impl ConvolutionIrHost for StandaloneConvolutionIrHost {
    fn active_ir_label(&self) -> String {
        let info = self.conv_bank.ui_info(0);
        if info.has_ir {
            return info.name;
        }
        if let Ok(guard) = self.params.ir_path.lock() {
            let trimmed = guard.trim();
            if !trimmed.is_empty() {
                if let Some(stem) = Path::new(trimmed).file_stem().and_then(|s| s.to_str()) {
                    return stem.to_string();
                }
            }
        }
        "<None>".to_string()
    }

    fn active_ir_duration_secs(&self) -> f32 {
        self.conv_bank.ui_info(0).duration_secs
    }

    fn impulse_tree(&self) -> DirectoryTree {
        self.tree.lock().map(|g| g.clone()).unwrap_or_default()
    }

    fn expanded_folder(&self) -> Option<String> {
        self.expanded.lock().ok().and_then(|g| g.clone())
    }

    fn open_folder(&self, cx: &mut EventContext, rel_path: &str) {
        if let Ok(mut g) = self.expanded.lock() {
            if g.as_deref() != Some(rel_path) {
                *g = Some(rel_path.to_string());
                cx.emit(UiKitEvent::ModUiChanged);
            }
        }
    }

    fn toggle_folder(&self, cx: &mut EventContext, rel_path: &str) {
        if let Ok(mut g) = self.expanded.lock() {
            if g.as_deref() == Some(rel_path) {
                *g = rel_path.rsplit_once('/').map(|(p, _)| p.to_string());
            } else {
                *g = Some(rel_path.to_string());
            }
            cx.emit(UiKitEvent::ModUiChanged);
        }
    }

    fn clear_ir(&self, cx: &mut EventContext) {
        if let Ok(mut g) = self.params.ir_path.lock() {
            g.clear();
        }
        self.conv_bank.set_slot_impulse(0, None);
        cx.emit(UiKitEvent::ModUiChanged);
    }

    fn browse_ir_file(&self, cx: &mut EventContext) {
        let params = self.params.clone();
        let start_dir = StandaloneFxConfig::load().effective_impulses_dir();
        std::thread::spawn(move || {
            let mut dlg = rfd::FileDialog::new().add_filter("WAV Impulse", &["wav", "WAV"]);
            if let Some(dir) = start_dir.filter(|s| !s.trim().is_empty()) {
                dlg = dlg.set_directory(PathBuf::from(dir));
            }
            if let Some(file) = dlg.pick_file() {
                if let Ok(mut g) = params.ir_path.lock() {
                    *g = file.to_string_lossy().into_owned();
                }
            }
        });
        cx.emit(UiKitEvent::ModUiChanged);
    }

    fn select_ir_entry(&self, cx: &mut EventContext, entry: &DirectoryFileEntry) {
        if let Ok(mut g) = self.params.ir_path.lock() {
            *g = entry.path.to_string_lossy().into_owned();
        }
        cx.emit(UiKitEvent::ModUiChanged);
    }

    fn step_ir(&self, cx: &mut EventContext, delta: i32) {
        let tree = self.impulse_tree();
        let entries = flatten_tree(&tree);
        if entries.is_empty() {
            return;
        }
        let cur = self
            .params
            .ir_path
            .lock()
            .ok()
            .map(|g| g.trim().to_string())
            .unwrap_or_default();
        let cur_idx = entries.iter().position(|e| e.path.to_string_lossy() == cur);
        let len = entries.len() as isize;
        let next_idx = match cur_idx {
            Some(i) => (i as isize + delta as isize).rem_euclid(len) as usize,
            None if delta >= 0 => 0,
            None => (len - 1) as usize,
        };
        if let Ok(mut g) = self.params.ir_path.lock() {
            *g = entries[next_idx].path.to_string_lossy().into_owned();
        }
        cx.emit(UiKitEvent::ModUiChanged);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_convolution_ui(
    cx: &mut Context,
    params: Arc<JConvolutionParams>,
    gui_context: Arc<dyn GuiContext>,
    conv_bank: Arc<ConvolutionBank>,
    scope_ring: Arc<FxScopeRing>,
    initial_theme: ThemePalette,
    initial_scale_pct: u32,
    initial_eq_tab: bool,
    persist_settings: bool,
) {
    let p_body = params.clone();
    let p_scope = params.clone();
    let bank_scope = conv_bank.clone();
    let tab_host = Arc::new(StandaloneSubTabHost {
        is_eq: AtomicBool::new(initial_eq_tab),
    });
    let bank_sync = conv_bank.clone();
    let ir_host = Arc::new(StandaloneConvolutionIrHost::new(params.clone(), conv_bank));

    build_standalone_fx_shell(
        cx,
        HEADER_SPEC,
        params,
        |p| &p.enabled,
        Some(|p| &p.stack),
        initial_theme,
        initial_scale_pct,
        persist_settings,
        move |cx| {
            // 60 Hz zero-child Binding observing ConvolutionBank::ui_rev so async IR loads
            // (including Load IR... dialog and SIZE/DECAY re-prep) refresh label + length live.
            let b_sync = bank_sync.clone();
            Binding::new(
                cx,
                StandaloneFxUiData::<JConvolutionParams>::params.map(move |_| b_sync.ui_rev()),
                |cx, _| {
                    cx.emit(UiKitEvent::ModValChanged);
                },
            );

            let p_sc = p_scope.clone();
            let b_sc = bank_scope.clone();
            let ring_sc = scope_ring.clone();
            build_convolution_fx_unit_body(
                cx,
                StandaloneFxUiData::<JConvolutionParams>::params,
                StandaloneFxUiData::<JConvolutionParams>::ui_rev,
                StandaloneFxUiData::<JConvolutionParams>::val_rev,
                StandaloneFxUiData::<JConvolutionParams>::ui_rev,
                p_body.clone(),
                gui_context.clone(),
                StandaloneConvolutionParams,
                tab_host.clone(),
                ir_host.clone(),
                None,
                move || {
                    let mut pre = [0.0_f32; FX_SCOPE_LEN];
                    let mut post = [0.0_f32; FX_SCOPE_LEN];
                    let activity = ring_sc.read_snapshot(&mut pre, &mut post);
                    let info = b_sc.ui_info(0);
                    FxSlotScopeSnapshot {
                        enabled: p_sc.enabled.value(),
                        fx_type: FxType::Convolution,
                        stack: p_sc.stack.value().clamp(1, 4) as u8,
                        eff_p: [
                            p_sc.size.value(),
                            p_sc.decay.value(),
                            p_sc.pre_delay.value(),
                            p_sc.mix.value(),
                        ],
                        eff_eq: [
                            p_sc.low_cut.value(),
                            p_sc.high_cut.value(),
                            p_sc.width.value(),
                            p_sc.ir_gain.value(),
                        ],
                        pre,
                        post,
                        activity,
                        conv_has_ir: info.has_ir,
                        conv_ir_secs: info.duration_secs,
                        conv_waveform: info.waveform_env,
                        ..FxSlotScopeSnapshot::default()
                    }
                },
                tokens::KNOB_FX_UNIT_2X2,
            );
        },
    );
}

pub fn create(
    params: Arc<JConvolutionParams>,
    editor_state: Arc<ViziaState>,
    conv_bank: Arc<ConvolutionBank>,
    scope_ring: Arc<FxScopeRing>,
) -> Option<Box<dyn Editor>> {
    create_standalone_fx_editor(editor_state, move |cx, gui_context, pal, scale_pct| {
        build_convolution_ui(
            cx,
            params.clone(),
            gui_context,
            conv_bank.clone(),
            scope_ring.clone(),
            pal,
            scale_pct,
            false,
            true,
        );
    })
}
