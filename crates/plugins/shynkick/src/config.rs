use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShynkickConfig {
    pub sample_root_dir: Option<PathBuf>,
    pub default_os_live: usize,
    pub default_os_render: usize,
    pub export_normalize_db: Option<f32>,
    pub export_trim_silence: bool,
    pub preset_embed_samples: bool,
    pub ui_scale: u32,
    pub theme: String,
}
impl Default for ShynkickConfig {
    fn default() -> Self {
        Self {
            sample_root_dir: None,
            default_os_live: 2,
            default_os_render: 4,
            export_normalize_db: Some(-0.3),
            export_trim_silence: true,
            preset_embed_samples: false,
            ui_scale: 100,
            theme: "Studio Amber".into(),
        }
    }
}
impl ShynkickConfig {
    fn path() -> Option<PathBuf> {
        jishyn_ui::theme::ecosystem_config_dir().map(|d| d.join("shynkick_config.json"))
    }
    pub fn load() -> Self {
        let mut c: Self = Self::path()
            .and_then(|p| fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        c.ui_scale = c.ui_scale.clamp(85, 200);
        for factor in [&mut c.default_os_live, &mut c.default_os_render] {
            *factor = (*factor).clamp(1, 8).next_power_of_two();
        }
        c
    }
    pub fn root(&self) -> Option<PathBuf> {
        self.sample_root_dir
            .clone()
            .or_else(|| std::env::home_dir().map(|p| p.join("Documents/JISHYN/Samples")))
    }
    pub fn save(&self) -> io::Result<()> {
        let path = Self::path().ok_or_else(|| io::Error::other("Missing config directory"))?;
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, serde_json::to_vec_pretty(self)?)
    }
}
#[test]
fn config_roundtrip() {
    for sample_root_dir in [None, Some("Library/Kicks".into())] {
        let config = ShynkickConfig {
            sample_root_dir,
            ..Default::default()
        };
        assert_eq!(
            config,
            serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap()
        );
    }
}
