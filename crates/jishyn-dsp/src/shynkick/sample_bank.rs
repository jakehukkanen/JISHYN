//! Offline sample browsing and export.
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SampleEntry {
    pub relative_path: PathBuf,
}
#[derive(Debug, Default)]
pub struct SampleFolderNode {
    pub relative_path: PathBuf,
    pub folders: Vec<SampleFolderNode>,
    pub samples: Vec<SampleEntry>,
}
#[derive(Debug)]
pub struct SampleLibraryIndex {
    pub tree: SampleFolderNode,
    pub entries: Vec<SampleEntry>,
}

fn folder(root: &Path, rel: &Path, entries: &mut Vec<SampleEntry>) -> io::Result<SampleFolderNode> {
    let mut node = SampleFolderNode {
        relative_path: rel.into(),
        ..Default::default()
    };
    let mut children = fs::read_dir(root.join(rel))?.collect::<io::Result<Vec<_>>>()?;
    children.sort_by_key(|e| e.file_name());
    for child in children {
        let path = rel.join(child.file_name());
        let kind = child.file_type()?;
        if kind.is_dir() {
            node.folders.push(folder(root, &path, entries)?);
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        {
            let entry = SampleEntry {
                relative_path: path,
            };
            entries.push(entry.clone());
            node.samples.push(entry);
        }
    }
    Ok(node)
}

pub fn scan_sample_root(root: &Path) -> io::Result<SampleLibraryIndex> {
    SampleLibraryIndex::scan(root)
}

impl SampleLibraryIndex {
    pub fn scan(root: &Path) -> io::Result<Self> {
        let mut entries = Vec::new();
        let tree = folder(root, Path::new(""), &mut entries)?;
        Ok(Self { tree, entries })
    }

    /// Wrap in the current folder without touching disk.
    pub fn step_sample(&self, current_rel: &Path, delta: isize) -> Option<&SampleEntry> {
        let mut node = &self.tree;
        for part in current_rel.parent()?.components() {
            let i = node
                .folders
                .binary_search_by(|child| {
                    child.relative_path.file_name().cmp(&Some(part.as_os_str()))
                })
                .ok()?;
            node = &node.folders[i];
        }
        let i = node
            .samples
            .binary_search_by(|s| s.relative_path.as_path().cmp(current_rel))
            .ok()?;
        let n = node.samples.len() as isize;
        node.samples
            .get(((i as isize + delta.rem_euclid(n)) % n) as usize)
    }

    pub fn resolve_sample_path(&self, root: &Path, rel_path: &Path) -> Option<PathBuf> {
        let exact = root.join(rel_path);
        if rel_path
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
            && exact.is_file()
        {
            return Some(exact);
        }
        let name = rel_path.file_name()?;
        self.entries
            .iter()
            .filter(|s| s.relative_path.file_name() == Some(name))
            .map(|s| root.join(&s.relative_path))
            .find(|p| p.is_file())
    }
}

pub fn resolve_sample_path(root: &Path, rel_path: &Path) -> Option<PathBuf> {
    SampleLibraryIndex::scan(root)
        .ok()?
        .resolve_sample_path(root, rel_path)
}

pub fn encode_wav_24bit(
    path: &Path,
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
    trim_silence_db: Option<f32>,
    normalize_db: Option<f32>,
) -> Result<(), String> {
    if left.len() != right.len()
        || !(1..=768000).contains(&sample_rate)
        || left.iter().chain(right).any(|x| !x.is_finite())
        || trim_silence_db
            .into_iter()
            .chain(normalize_db)
            .any(|v| !v.is_finite())
    {
        return Err("Invalid stereo audio or export settings".into());
    }
    let peak = |i: usize| left[i].abs().max(right[i].abs());
    let mut range = 0..left.len();
    if let Some(db) = trim_silence_db {
        let threshold = 10f32.powf(db / 20.);
        let audible = |&i: &usize| peak(i) > threshold;
        let start = range.clone().find(audible).unwrap_or(0);
        let end = range.clone().rfind(audible).map_or(0, |i| i + 1);
        range = start..end;
    }
    let gain = if let Some(db) = normalize_db {
        let max = range.clone().map(peak).fold(0., f32::max);
        if max > 0. {
            10f64.powf(db.min(0.) as f64 / 20.) / max as f64
        } else {
            1.
        }
    } else {
        1.
    };
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for i in range {
        for x in [left[i], right[i]] {
            let pcm = (x as f64 * gain * 8388608.)
                .round()
                .clamp(-8388608., 8388607.) as i32;
            writer.write_sample(pcm).map_err(|e| e.to_string())?;
        }
    }
    writer.finalize().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shynkick::*;
    #[test]
    fn wav_roundtrip() {
        let path = std::env::temp_dir().join(format!("roundtrip-{}.wav", std::process::id()));
        encode_wav_24bit(
            &path,
            &[0., 0.25, 0., 0.],
            &[0., 0., -0.5, 0.],
            48000,
            Some(-80.),
            Some(-0.3),
        )
        .unwrap();
        let sample = decode_wav_file(&path, None).unwrap();
        assert_eq!(
            decode_wav_file(&path, Some(96000)).unwrap().samples_l.len(),
            4
        );
        fs::remove_file(path).unwrap();
        let peak = 10f32.powf(-0.3 / 20.);
        assert_eq!(sample.samples_l.len(), 2);
        assert!((sample.samples_l[0] - peak / 2.).abs() < 1e-6);
        assert!((sample.samples_r[1] + peak).abs() < 1e-6);
        assert!((sample.preview_peaks[128] - peak).abs() < 1e-6);
        let mut state = SamplerState::default();
        state.sample = Some(sample.into());
        let mut p = SamplerParams::default();
        state.trigger(&p, 48000.);
        let normal = state.process_sample(1.);
        assert!(normal[0] > 0.);
        p.phase_invert = true;
        state.trigger(&p, 48000.);
        assert_eq!(state.process_sample(1.), normal.map(|x| -x));
    }
    #[test]
    fn library_navigation() {
        let root = std::env::temp_dir().join(format!("samples-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("new/sub")).unwrap();
        for file in [
            "new/b.WAV",
            "new/a.wav",
            "new/sub/c.wav",
            "d.wav",
            "ignore.txt",
        ] {
            fs::write(root.join(file), []).unwrap();
        }
        let index = SampleLibraryIndex::scan(&root).unwrap();
        assert_eq!(index.entries.len(), 4);
        let a = Path::new("new/a.wav");
        for delta in [-1, 1] {
            assert_eq!(
                index.step_sample(a, delta).unwrap().relative_path,
                Path::new("new/b.WAV")
            );
        }
        assert_eq!(index.resolve_sample_path(&root, a), Some(root.join(a)));
        assert_eq!(
            resolve_sample_path(&root, Path::new("old/a.wav")),
            Some(root.join(a))
        );
        assert_eq!(resolve_sample_path(&root, Path::new("missing.wav")), None);
        fs::remove_dir_all(root).unwrap();
    }
}
