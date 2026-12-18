//! Portable step sequences and LFO curves, independent of slot and transport settings.
use std::io::Read;
use std::path::Path;

use jishyn_dsp::{MAX_MODSEQ_STEPS, ModSeqStep, ModSeqStepBank, MsegCurve, NUM_MODSEQS};
use serde::{Deserialize, Serialize};

pub const MOD_PRESET_SCHEMA_VERSION: u32 = 1;

fn default_mod_preset_version() -> u32 {
    MOD_PRESET_SCHEMA_VERSION
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModCurvePresetKind {
    ModSeq,
    Lfo,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum ModCurvePresetPayload {
    ModSeq {
        #[serde(deserialize_with = "jishyn_dsp::serde_lenient::fixed_array")]
        steps: [ModSeqStep; MAX_MODSEQ_STEPS],
    },
    Lfo {
        curve: MsegCurve,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModCurvePresetFile {
    #[serde(default = "default_mod_preset_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub name: String,
    #[serde(flatten)]
    pub payload: ModCurvePresetPayload,
}

impl ModCurvePresetFile {
    pub fn from_modseq(name: impl Into<String>, steps: [ModSeqStep; MAX_MODSEQ_STEPS]) -> Self {
        Self {
            schema_version: MOD_PRESET_SCHEMA_VERSION,
            name: name.into(),
            payload: ModCurvePresetPayload::ModSeq { steps },
        }
    }

    pub fn from_lfo(name: impl Into<String>, curve: MsegCurve) -> Self {
        Self {
            schema_version: MOD_PRESET_SCHEMA_VERSION,
            name: name.into(),
            payload: ModCurvePresetPayload::Lfo { curve },
        }
    }

    pub fn kind(&self) -> ModCurvePresetKind {
        match self.payload {
            ModCurvePresetPayload::ModSeq { .. } => ModCurvePresetKind::ModSeq,
            ModCurvePresetPayload::Lfo { .. } => ModCurvePresetKind::Lfo,
        }
    }

    pub fn apply_to(&self, bank: &mut ModSeqStepBank, slot: usize) -> bool {
        if slot >= NUM_MODSEQS {
            return false;
        }
        match self.payload {
            ModCurvePresetPayload::ModSeq { steps } => bank.seqs[slot] = steps,
            ModCurvePresetPayload::Lfo { curve } => bank.msegs[slot] = curve,
        }
        true
    }

    pub fn display_name(&self, path: &Path) -> String {
        let name = self.name.trim();
        if !name.is_empty() {
            return name.to_owned();
        }
        path.file_stem()
            .and_then(|s| s.to_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Preset")
            .to_owned()
    }

    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        super::config::write_text_atomic(path, &json).map_err(|e| e.to_string())
    }

    pub fn load_from_file(path: &Path, expected_kind: ModCurvePresetKind) -> Result<Self, String> {
        // Bound input even if a file grows after it was selected.
        const LIMIT: u64 = 1024 * 1024;
        let mut json = String::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(LIMIT + 1).read_to_string(&mut json))
            .map_err(|e| e.to_string())?;
        if json.len() as u64 > LIMIT {
            return Err("Curve preset exceeds 1 MiB".into());
        }
        // DSP deserializers accept missing/null buffers in older full patches.
        // A standalone preset must actually supply the selected buffer.
        let value: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        match value["kind"].as_str() {
            Some("modseq") if value["steps"].is_array() => {}
            Some("lfo") if value["curve"]["nodes"].is_array() => {}
            _ => return Err("Missing or invalid curve preset data".into()),
        }
        let preset: Self = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if preset.schema_version != MOD_PRESET_SCHEMA_VERSION {
            return Err(format!(
                "Unsupported curve preset version {}",
                preset.schema_version
            ));
        }
        if preset.kind() != expected_kind {
            return Err(format!(
                "Expected {expected_kind:?} preset, got {:?}",
                preset.kind()
            ));
        }
        Ok(preset)
    }
}

#[cfg(test)]
mod tests {
    use super::ModCurvePresetKind::{Lfo, ModSeq};
    use super::*;
    use jishyn_dsp::{LfoPreset, ModSeqStepShape, ModSeqStepSpan};
    use std::fs;

    fn with_file(test: impl FnOnce(&Path)) {
        let dir = std::env::temp_dir().join(format!(
            "jishyn-curves-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir_all(&dir).unwrap();
        test(&dir.join("Pattern.json"));
        fs::remove_dir_all(dir).unwrap();
    }

    fn sequence() -> ModCurvePresetFile {
        ModCurvePresetFile::from_modseq(
            "  Steps ",
            std::array::from_fn(|i| ModSeqStep {
                start_level: i as f32 / 32.0,
                end_level: 1.0 - i as f32 / 32.0,
                tension: i as f32 / 16.0 - 1.0,
                shape: if i % 2 == 0 {
                    ModSeqStepShape::Triangle
                } else {
                    ModSeqStepShape::RampUp
                },
                span: if i % 2 == 0 {
                    ModSeqStepSpan::HalfFirst
                } else {
                    ModSeqStepSpan::HalfSecond
                },
            }),
        )
    }

    fn lfo() -> ModCurvePresetFile {
        let mut curve = LfoPreset::Triangle.to_mseg();
        curve.nodes[0].tension = -0.5;
        curve.nodes[1].tension = 0.75;
        ModCurvePresetFile::from_lfo("", curve)
    }

    #[test]
    fn modseq_preset_roundtrip_preserves_all_32_steps() {
        with_file(|path| {
            sequence().save_to_file(path).unwrap();
            let preset = ModCurvePresetFile::load_from_file(path, ModSeq).unwrap();
            assert_eq!(preset, sequence());
            assert_eq!(preset.display_name(path), "Steps");
        });
    }

    #[test]
    fn lfo_preset_roundtrip_preserves_mseg_curve() {
        with_file(|path| {
            lfo().save_to_file(path).unwrap();
            let preset = ModCurvePresetFile::load_from_file(path, Lfo).unwrap();
            assert_eq!(preset, lfo());
            assert_eq!(preset.display_name(path), "Pattern");
        });
    }

    #[test]
    fn load_rejects_mismatched_kind_and_full_synth_patch() {
        with_file(|path| {
            for (file, wrong) in [(lfo(), ModSeq), (sequence(), Lfo)] {
                file.save_to_file(path).unwrap();
                assert!(ModCurvePresetFile::load_from_file(path, wrong).is_err());
            }
            for json in [
                serde_json::to_string(&crate::presets::JishynPatch::default()).unwrap(),
                "{".into(),
                r#"{"kind":"lfo"}"#.into(),
                r#"{"kind":"modseq","steps":[],"schema_version":2}"#.into(),
            ] {
                fs::write(path, json).unwrap();
                for kind in [ModSeq, Lfo] {
                    assert!(ModCurvePresetFile::load_from_file(path, kind).is_err());
                }
            }
        });
    }

    #[test]
    fn load_clamps_corrupted_values_leniently() {
        with_file(|path| {
            fs::write(path, r#"{"kind":"modseq","steps":[{"start_level":-4,"end_level":9,"tension":7,"shape":"unknown"}]}"#).unwrap();
            let preset = ModCurvePresetFile::load_from_file(path, ModSeq).unwrap();
            let ModCurvePresetPayload::ModSeq { steps } = preset.payload else {
                panic!()
            };
            assert_eq!(
                steps[0],
                ModSeqStep {
                    start_level: 0.0,
                    end_level: 1.0,
                    tension: 1.0,
                    ..Default::default()
                }
            );
            assert_eq!(steps[31], ModSeqStep::default());
        });
    }

    #[test]
    fn scan_mod_preset_tree_discovers_nested_json_only() {
        with_file(|path| {
            let dir = path.parent().unwrap();
            sequence()
                .save_to_file(&dir.join("A/B/Nested.json"))
                .unwrap();
            for name in [".hidden.json", "other.txt", ".hidden/Other.json"] {
                lfo().save_to_file(&dir.join(name)).unwrap();
            }
            let tree = crate::presets::scan_mod_preset_tree_in(dir);
            let files = crate::presets::flatten_directory_tree(&tree);
            assert_eq!(files.len(), 1);
            assert_eq!(files[0].path, dir.join("A/B/Nested.json"));
        });
    }

    #[test]
    fn failed_replacement_removes_temp_file() {
        with_file(|path| {
            fs::create_dir(path).unwrap();
            assert!(sequence().save_to_file(path).is_err());
            assert!(path.is_dir());
            assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        });
    }

    #[test]
    fn only_target_buffer_changes() {
        for slot in 0..NUM_MODSEQS {
            let mut bank = ModSeqStepBank::default();
            let mut expected = bank;
            assert!(sequence().apply_to(&mut bank, slot));
            assert_ne!(bank.seqs[slot], expected.seqs[slot]);
            expected.seqs[slot] = bank.seqs[slot];
            assert_eq!(bank, expected);
            assert!(lfo().apply_to(&mut bank, slot));
            assert_ne!(bank.msegs[slot], expected.msegs[slot]);
            expected.msegs[slot] = bank.msegs[slot];
            assert_eq!(bank, expected);
            assert!(!sequence().apply_to(&mut bank, NUM_MODSEQS));
            assert_eq!(bank, expected);
        }
    }
}
