use super::PitchClassStateParam as State;
use crate::{controls::CascadeEntry, theme::ecosystem_config_dir};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub type Notes = [State; 12];
type Group = (&'static str, &'static [(&'static str, &'static [usize])]);
const GROUPS: &[Group] = &[
    (
        "Basic",
        &[
            ("Major", &[0, 2, 4, 5, 7, 9, 11]),
            ("Minor", &[0, 2, 3, 5, 7, 8, 10]),
            ("Pentatonic Maj", &[0, 2, 4, 7, 9]),
            ("Pentatonic Min", &[0, 3, 5, 7, 10]),
            ("Chromatic", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
        ],
    ),
    (
        "Chords",
        &[
            ("Maj7", &[0, 4, 7, 11]),
            ("Min7", &[0, 3, 7, 10]),
            ("Maj9", &[0, 2, 4, 7, 11]),
            ("Min9", &[0, 2, 3, 7, 10]),
            ("Dom7", &[0, 4, 7, 10]),
            ("Add9", &[0, 2, 4, 7]),
            ("Sus2", &[0, 2, 7]),
            ("Sus4", &[0, 5, 7]),
            ("Power (5th)", &[0, 7]),
        ],
    ),
    (
        "Modes",
        &[
            ("Dorian", &[0, 2, 3, 5, 7, 9, 10]),
            ("Phrygian", &[0, 1, 3, 5, 7, 8, 10]),
            ("Lydian", &[0, 2, 4, 6, 7, 9, 11]),
            ("Mixolydian", &[0, 2, 4, 5, 7, 9, 10]),
            ("Locrian", &[0, 1, 3, 5, 6, 8, 10]),
        ],
    ),
    (
        "Exotic",
        &[
            ("Harmonic Minor", &[0, 2, 3, 5, 7, 8, 11]),
            ("Melodic Minor", &[0, 2, 3, 5, 7, 9, 11]),
            ("Phrygian Dom", &[0, 1, 4, 5, 7, 8, 10]),
            ("Whole Tone", &[0, 2, 4, 6, 8, 10]),
            ("Diminished", &[0, 2, 3, 5, 6, 8, 9, 11]),
        ],
    ),
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Scale {
    name: String,
    notes: Notes,
}

pub fn rotated(mut notes: Notes, old: usize, new: usize) -> Notes {
    notes.rotate_right((new + 12 - old) % 12);
    notes
}
pub trait ScaleSource {
    fn normalized(&self) -> Notes;
}
impl ScaleSource for Notes {
    fn normalized(&self) -> Notes {
        *self
    }
}
impl<T: ScaleSource> ScaleSource for std::sync::Arc<T> {
    fn normalized(&self) -> Notes {
        self.as_ref().normalized()
    }
}
fn pattern(steps: &[usize]) -> Notes {
    let mut notes = [State::Remap; 12];
    for &i in steps {
        notes[i] = State::Active;
    }
    notes
}
pub fn display(p: &impl ScaleSource, user: &[Scale]) -> String {
    let notes = p.normalized();
    if let Some(item) = user.iter().find(|item| item.notes == notes) {
        return item.name.clone();
    }
    GROUPS
        .iter()
        .flat_map(|(_, items)| items.iter())
        .find(|(_, steps)| pattern(steps) == notes)
        .map_or("Custom", |item| item.0)
        .into()
}
pub fn menu() -> Vec<CascadeEntry<Option<Notes>>> {
    use CascadeEntry::*;
    let mut tree: Vec<_> = GROUPS
        .iter()
        .map(|&(label, items)| Category {
            label: label.into(),
            children: items
                .iter()
                .map(|&(name, steps)| Leaf {
                    label: name.into(),
                    value: Some(pattern(steps)),
                })
                .collect(),
        })
        .collect();
    let mut children: Vec<_> = load()
        .into_iter()
        .map(|s| Leaf {
            label: s.name,
            value: Some(s.notes),
        })
        .collect();
    children.push(Leaf {
        label: "+ Save Current…".into(),
        value: None,
    });
    tree.push(Category {
        label: "User".into(),
        children,
    });
    tree
}
fn path() -> Result<PathBuf, String> {
    ecosystem_config_dir()
        .map(|d| d.join("j-color-scales.json"))
        .ok_or_else(|| "Config folder unavailable".into())
}
fn read(path: &Path) -> Result<Vec<Scale>, String> {
    match fs::read(path) {
        Ok(data) => serde_json::from_slice(&data).map_err(|_| "Invalid scale file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(_) => Err("Cannot read scales".into()),
    }
}
pub fn load() -> Vec<Scale> {
    path().and_then(|p| read(&p)).unwrap_or_default()
}
pub fn save(name: &str, p: &impl ScaleSource) -> Result<Vec<Scale>, String> {
    store(&path()?, name.trim(), p.normalized())
}
fn store(path: &Path, name: &str, notes: Notes) -> Result<Vec<Scale>, String> {
    if name.is_empty() || name.chars().count() > 16 || name.chars().any(char::is_control) {
        return Err("Use 1–16 characters".into());
    }
    fs::create_dir_all(path.parent().unwrap()).map_err(|_| "Cannot create config folder")?;
    let tmp = path.with_extension("tmp");
    let mut file = fs::File::create_new(&tmp).map_err(|_| "Cannot create scale file")?;
    let result = (|| {
        let mut scales = read(path)?;
        scales.retain(|s| s.name != name);
        scales.push(Scale {
            name: name.into(),
            notes,
        });
        let data = serde_json::to_vec_pretty(&scales).map_err(|_| "Cannot encode scales")?;
        file.write_all(&data)
            .and_then(|_| fs::rename(&tmp, path))
            .map_err(|_| "Cannot save scales")?;
        Ok(scales)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
#[test]
fn three_state_scale_roundtrip() {
    let path = std::env::temp_dir().join(format!("color-scales-{}.json", std::process::id()));
    let mut notes = pattern(&[2, 6, 9]);
    notes[3] = State::Suppress;
    let normalized = rotated(notes, 2, 0);
    assert_eq!(normalized[1], State::Suppress);
    let saved = store(&path, "Test", normalized).unwrap();
    let loaded = read(&path).unwrap();
    assert_eq!(loaded, saved);
    assert_eq!(rotated(loaded[0].notes, 0, 2), notes);
    assert!(!path.with_extension("tmp").exists());
    fs::remove_file(path).unwrap();
}
