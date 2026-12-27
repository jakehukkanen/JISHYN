//! Local configuration (`presets_dir` / `wavetables_dir`) and recursive directory tree scanning.

use std::path::{Path, PathBuf};

use super::ModCurvePresetKind;
use serde::{Deserialize, Serialize};

fn default_theme_name() -> String {
    "Studio Amber".to_string()
}

fn default_ui_scale() -> u32 {
    100
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JishynConfig {
    #[serde(default)]
    pub default_curve_floor_db: jishyn_dsp::CurveFloorDb,
    #[serde(default)]
    pub presets_dir: Option<String>,
    #[serde(default)]
    pub wavetables_dir: Option<String>,
    #[serde(default)]
    pub impulses_dir: Option<String>,
    #[serde(default = "default_theme_name")]
    pub theme: String,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: u32,
    #[serde(default)]
    pub folders_initialized: bool,
    #[serde(default)]
    pub show_osc_wt_tab: bool,
    #[serde(default)]
    pub show_header_osc_scopes: bool,
    #[serde(default = "default_true")]
    pub filter_drive_db: bool,
    #[serde(default)]
    pub osc_warp_drive_db: bool,
}

impl Default for JishynConfig {
    fn default() -> Self {
        Self {
            presets_dir: None,
            wavetables_dir: None,
            impulses_dir: None,
            default_curve_floor_db: Default::default(),
            theme: default_theme_name(),
            ui_scale: default_ui_scale(),
            folders_initialized: false,
            show_osc_wt_tab: false,
            show_header_osc_scopes: false,
            filter_drive_db: true,
            osc_warp_drive_db: false,
        }
    }
}

impl JishynConfig {
    pub fn default_content_root() -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        let home = std::env::var_os("USERPROFILE");
        #[cfg(not(target_os = "windows"))]
        let home = std::env::var_os("HOME");
        let root = home
            .filter(|h| !h.is_empty())
            .map(|h| PathBuf::from(h).join("Documents").join("JISHYN"));
        #[cfg(target_os = "windows")]
        let root = root.or_else(|| {
            std::env::var_os("APPDATA")
                .filter(|p| !p.is_empty())
                .map(|p| PathBuf::from(p).join("jishyn"))
        });
        root
    }

    pub fn default_modseq_presets_dir() -> Option<PathBuf> {
        Self::default_content_root().map(|root| root.join("ModSeq"))
    }

    pub fn default_lfo_presets_dir() -> Option<PathBuf> {
        Self::default_content_root().map(|root| root.join("LFO"))
    }

    pub fn mod_preset_dir(kind: ModCurvePresetKind) -> Option<PathBuf> {
        match kind {
            ModCurvePresetKind::ModSeq => Self::default_modseq_presets_dir(),
            ModCurvePresetKind::Lfo => Self::default_lfo_presets_dir(),
        }
    }

    pub fn ensure_mod_preset_dir(kind: ModCurvePresetKind) -> Option<PathBuf> {
        let dir = Self::mod_preset_dir(kind)?;
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir)
    }

    pub fn default_presets_dir() -> Option<PathBuf> {
        Self::default_content_root().map(|root| root.join("Presets"))
    }

    pub fn default_wavetables_dir() -> Option<PathBuf> {
        Self::default_content_root().map(|root| root.join("Wavetables"))
    }

    pub fn default_impulses_dir() -> Option<PathBuf> {
        Self::default_content_root().map(|root| root.join("Impulses"))
    }

    pub fn ensure_default_folders(&mut self) -> bool {
        Self::default_content_root().is_some_and(|root| self.ensure_default_folders_in(&root))
    }

    fn ensure_default_folders_in(&mut self, root: &Path) -> bool {
        if self.folders_initialized {
            return false;
        }
        self.populate_folders(root, false)
    }

    pub fn reset_default_folders(&mut self) -> bool {
        Self::default_content_root().is_some_and(|root| self.reset_default_folders_in(&root))
    }

    fn reset_default_folders_in(&mut self, root: &Path) -> bool {
        self.populate_folders(root, true)
    }

    fn populate_folders(&mut self, root: &Path, reset: bool) -> bool {
        let mut changed = false;
        for (slot, name) in [
            (&mut self.presets_dir, "Presets"),
            (&mut self.wavetables_dir, "Wavetables"),
            (&mut self.impulses_dir, "Impulses"),
        ] {
            let missing = slot.as_deref().is_none_or(|s| s.trim().is_empty());
            if !reset && !missing {
                continue;
            }
            let path = root.join(name);
            if std::fs::create_dir_all(&path).is_ok() {
                *slot = Some(path.to_string_lossy().into_owned());
            } else if missing {
                // Keep any working custom path if a reset fails.
                *slot = None;
            }
            changed = true;
        }
        self.folders_initialized |= changed;
        changed
    }

    #[allow(dead_code)]
    pub fn themes_dir() -> Option<PathBuf> {
        jishyn_ui::theme::themes_dir()
    }
    pub fn config_file_path() -> Option<PathBuf> {
        #[cfg(target_os = "macos")]
        {
            std::env::var_os("HOME").map(|h| {
                PathBuf::from(h)
                    .join("Library")
                    .join("Application Support")
                    .join("jishyn")
                    .join("config.json")
            })
        }
        #[cfg(target_os = "windows")]
        {
            std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("jishyn").join("config.json"))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            std::env::var_os("HOME").map(|h| {
                PathBuf::from(h)
                    .join(".config")
                    .join("jishyn")
                    .join("config.json")
            })
        }
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_file_path() else {
            return Self::default();
        };
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = Self::config_file_path() else {
            return Err("Could not determine config directory".to_string());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;
        write_text_atomic(&path, &json).map_err(|e| format!("Failed to write config: {e}"))
    }
}

pub(super) fn write_text_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}.{}.tmp", std::process::id(), id));
    let mut file = std::fs::File::create_new(&tmp)?;
    let result = file.write_all(content.as_bytes());
    drop(file);
    result
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
}

pub use jishyn_ui::controls::{DirectoryFileEntry, DirectoryFolder, DirectoryTree};

fn is_hidden_name(path: &std::path::Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.starts_with('.'))
}

fn collect_dir_entries(
    root: &std::path::Path,
    dir: &std::path::Path,
    ext_lower: &str,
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
    for entry in rd.filter_map(|res| res.ok()) {
        let path = entry.path();
        if is_hidden_name(&path) {
            continue;
        }
        let (is_dir, is_file) = match entry.file_type() {
            Ok(ft) if ft.is_symlink() => (path.is_dir(), path.is_file()),
            Ok(ft) => (ft.is_dir(), ft.is_file()),
            Err(_) => (path.is_dir(), path.is_file()),
        };
        if is_dir {
            subdirs.push(path);
        } else if is_file {
            let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
                continue;
            };
            if ext.to_ascii_lowercase() != ext_lower {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            files.push(DirectoryFileEntry {
                name: name.to_string(),
                path,
            });
        }
    }
    files.sort_by_key(|a| a.name.to_lowercase());
    subdirs.sort_by(|a, b| {
        a.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase()
            .cmp(
                &b.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase(),
            )
    });

    let mut folders = Vec::new();
    for sub in subdirs {
        let (sub_files, sub_subfolders) = collect_dir_entries(root, &sub, ext_lower, depth + 1);
        if sub_files.is_empty() && sub_subfolders.is_empty() {
            continue;
        }
        let name = sub
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let rel_path = sub
            .strip_prefix(root)
            .map(|rel| rel.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| name.clone());
        folders.push(DirectoryFolder {
            name,
            rel_path,
            files: sub_files,
            subfolders: sub_subfolders,
        });
    }

    (files, folders)
}

pub fn scan_directory_tree(dir: Option<&str>, ext_lower: &str) -> DirectoryTree {
    let Some(dir_str) = dir.filter(|s| !s.trim().is_empty()) else {
        return DirectoryTree::default();
    };
    let root = std::path::Path::new(dir_str);
    let (root_files, folders) = collect_dir_entries(root, root, ext_lower, 0);
    DirectoryTree {
        root_files,
        folders,
    }
}

pub fn scan_mod_preset_tree_in(dir: &Path) -> DirectoryTree {
    scan_directory_tree(dir.to_str(), "json")
}

fn scan_mod_tree(kind: ModCurvePresetKind) -> DirectoryTree {
    JishynConfig::ensure_mod_preset_dir(kind)
        .as_deref()
        .map(scan_mod_preset_tree_in)
        .unwrap_or_default()
}

pub fn scan_modseq_preset_tree() -> DirectoryTree {
    scan_mod_tree(ModCurvePresetKind::ModSeq)
}

pub fn scan_lfo_preset_tree() -> DirectoryTree {
    scan_mod_tree(ModCurvePresetKind::Lfo)
}

pub fn scan_preset_tree(dir: Option<&str>) -> DirectoryTree {
    scan_directory_tree(dir, "json")
}

pub fn scan_wavetable_tree(dir: Option<&str>) -> DirectoryTree {
    scan_directory_tree(dir, "wav")
}

pub fn scan_impulse_tree(dir: Option<&str>) -> DirectoryTree {
    scan_directory_tree(dir, "wav")
}

fn collect_folder_files(folders: &[DirectoryFolder], out: &mut Vec<DirectoryFileEntry>) {
    for folder in folders {
        out.extend(folder.files.iter().cloned());
        collect_folder_files(&folder.subfolders, out);
    }
}

pub fn flatten_directory_tree(tree: &DirectoryTree) -> Vec<DirectoryFileEntry> {
    let mut entries = tree.root_files.clone();
    collect_folder_files(&tree.folders, &mut entries);
    entries
}

pub(super) fn scan_extension(dir: Option<&str>, ext_lower: &str) -> Vec<DirectoryFileEntry> {
    let tree = scan_directory_tree(dir, ext_lower);
    let mut entries = tree.root_files;
    collect_folder_files(&tree.folders, &mut entries);
    entries
}

pub fn scan_presets(dir: Option<&str>) -> Vec<DirectoryFileEntry> {
    scan_extension(dir, "json")
}

#[cfg(test)]
pub fn scan_wavetables(dir: Option<&str>) -> Vec<DirectoryFileEntry> {
    scan_extension(dir, "wav")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_deserialization_defaults_show_osc_wt_tab_false_when_absent() {
        let legacy_json = r#"{"theme":"Studio Amber","ui_scale":100,"gear_radius":0.32}"#;
        let cfg: JishynConfig = serde_json::from_str(legacy_json).expect("valid legacy config");
        assert!(!cfg.show_osc_wt_tab);
        assert!(!cfg.show_header_osc_scopes);
        assert!(cfg.filter_drive_db);
        assert!(!cfg.osc_warp_drive_db);
    }

    fn with_root(test: impl FnOnce(&Path)) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "jishyn-{}-{}-{}",
            NEXT_ID.fetch_add(1, Ordering::Relaxed),
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        test(&root);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn assert_defaults(cfg: &JishynConfig, root: &Path) {
        assert!(cfg.folders_initialized);
        for (dir, name) in [
            (&cfg.presets_dir, "Presets"),
            (&cfg.wavetables_dir, "Wavetables"),
            (&cfg.impulses_dir, "Impulses"),
        ] {
            assert_eq!(dir.as_deref(), root.join(name).to_str());
            assert!(root.join(name).is_dir());
        }
    }

    #[test]
    fn config_deserialization_ignores_legacy_gear_radius_and_defaults_folders_initialized_false() {
        let cfg: JishynConfig = serde_json::from_str(r#"{"gear_radius":0.32}"#).unwrap();
        assert_eq!(cfg, JishynConfig::default());
        assert!(!cfg.folders_initialized);
    }

    #[test]
    fn ensure_default_folders_creates_all_three_on_fresh_config() {
        with_root(|root| {
            let mut cfg = JishynConfig::default();
            assert!(cfg.ensure_default_folders_in(root));
            assert_defaults(&cfg, root);
        });
    }

    #[test]
    fn ensure_default_folders_preserves_existing_custom_dirs_and_fills_missing() {
        with_root(|root| {
            let mut cfg = JishynConfig {
                presets_dir: Some("custom".into()),
                ..Default::default()
            };
            assert!(cfg.ensure_default_folders_in(root));
            assert!(cfg.folders_initialized);
            assert_eq!(cfg.presets_dir.as_deref(), Some("custom"));
            assert!(!root.join("Presets").exists());
            assert_eq!(
                cfg.wavetables_dir.as_deref(),
                root.join("Wavetables").to_str()
            );
            assert_eq!(cfg.impulses_dir.as_deref(), root.join("Impulses").to_str());
            assert!(root.join("Wavetables").is_dir() && root.join("Impulses").is_dir());
        });
    }

    #[test]
    fn ensure_default_folders_noop_when_all_dirs_already_configured() {
        with_root(|root| {
            let mut cfg = JishynConfig {
                presets_dir: Some("p".into()),
                wavetables_dir: Some("w".into()),
                impulses_dir: Some("i".into()),
                ..Default::default()
            };
            let original = cfg.clone();
            assert!(!cfg.ensure_default_folders_in(root));
            assert_eq!(cfg, original);
            assert_eq!(root.read_dir().unwrap().count(), 0);
        });
    }

    #[test]
    fn ensure_default_folders_respects_cleared_dirs_once_initialized() {
        with_root(|root| {
            let mut cfg = JishynConfig {
                folders_initialized: true,
                ..Default::default()
            };
            assert!(!cfg.ensure_default_folders_in(root));
            assert_eq!(cfg.presets_dir, None);
            assert_eq!(root.read_dir().unwrap().count(), 0);
        });
    }

    #[test]
    fn reset_default_folders_recreates_and_overwrites_all_three() {
        with_root(|root| {
            let mut cfg = JishynConfig {
                folders_initialized: true,
                presets_dir: Some("custom".into()),
                ..Default::default()
            };
            assert!(cfg.reset_default_folders_in(root));
            assert_defaults(&cfg, root);
        });
    }

    #[test]
    fn creation_failure_leaves_blank_slot_unset_and_continues() {
        with_root(|root| {
            std::fs::write(root.join("Presets"), "").unwrap();
            let mut cfg = JishynConfig {
                presets_dir: Some("  ".into()),
                ..Default::default()
            };
            assert!(cfg.ensure_default_folders_in(root));
            assert_eq!(cfg.presets_dir, None);
            assert!(cfg.folders_initialized && root.join("Impulses").is_dir());
        });
    }
}
