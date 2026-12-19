use super::*;
use std::path::PathBuf;
fn select(cx: &mut EventContext, path: PathBuf) {
    let i = Ui::focus.get(cx);
    let p = Ui::params.get(cx);
    if p.layers()[i].kind.value() != LayerKindParam::Sampler {
        return;
    }
    p.embedded.lock().unwrap()[i] = None;
    p.sample_paths.lock().unwrap()[i] = path;
    Ui::reference
        .get(cx)
        .audition
        .store(false, Ordering::Release);
    *Ui::library.get(cx).preview.lock().unwrap() = Some(i);
}
pub fn step(cx: &mut EventContext, delta: isize) {
    let Some(index) = Ui::library.get(cx).index.lock().unwrap().clone() else {
        return;
    };
    let current = Ui::params.get(cx).sample_paths.lock().unwrap()[Ui::focus.get(cx)].clone();
    if let Some(entry) = index.step_sample(&current, delta).or_else(|| {
        if delta > 0 {
            index.entries.first()
        } else {
            index.entries.last()
        }
    }) {
        select(cx, entry.relative_path.clone());
    }
}
fn tree(node: &SampleFolderNode, q: &str) -> DirectoryTree {
    let root_files = node
        .samples
        .iter()
        .filter(|s| s.relative_path.to_string_lossy().to_lowercase().contains(q))
        .map(|s| DirectoryFileEntry {
            name: s
                .relative_path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into(),
            path: s.relative_path.clone(),
        })
        .collect();
    let folders = node
        .folders
        .iter()
        .filter_map(|f| {
            let children = tree(f, q);
            (q.is_empty() || !children.is_empty()).then(|| DirectoryFolder {
                name: f
                    .relative_path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into(),
                rel_path: f.relative_path.to_string_lossy().replace('\\', "/"),
                files: children.root_files,
                subfolders: children.folders,
            })
        })
        .collect();
    DirectoryTree {
        root_files,
        folders,
    }
}
pub fn mount(cx: &mut Context) {
    Binding::new(cx, Ui::browser, |cx, open| {
        if !open.get(cx) {
            return;
        }
        settings_modal::overlay(cx, "Sample Browser", Action::Browser, |cx| {
            row(cx, |cx| {
                Textbox::new(cx, Ui::search)
                    .placeholder("Search samples")
                    .on_edit(|cx, q| cx.emit(Action::Search(q)))
                    .height(Pixels(CONTROL_H * 1.5))
                    .width(Stretch(1.));
                button(cx, "Settings", CONTROL_H * 4., |cx| {
                    cx.emit(Action::Settings)
                });
            });
            Binding::new(
                cx,
                Ui::library.map(|l| l.index.lock().unwrap().clone()),
                |cx, index| {
                    let Some(index) = index.get(cx) else {
                        Label::new(cx, "Choose a sample folder in Settings");
                        return;
                    };
                    Binding::new(cx, Ui::search, move |cx, q| {
                        let filtered = tree(&index.tree, &q.get(cx).to_lowercase());
                        if filtered.is_empty() {
                            Label::new(cx, "No matching WAV files");
                            return;
                        }
                        Binding::new(cx, Ui::folder, move |cx, folder| {
                            let expanded = folder.get(cx);
                            let filtered = filtered.clone();
                            ScrollView::new(cx, 0., 0., true, false, move |cx| {
                                build_directory_tree_items(
                                    cx,
                                    filtered,
                                    expanded,
                                    |cx, path| cx.emit(Action::Folder(Some(path.into()))),
                                    |cx, path| {
                                        cx.emit(Action::Folder(
                                            fx_rack::convolution_ops::toggled_folder(
                                                Ui::folder.get(cx).as_deref(),
                                                path,
                                            ),
                                        ))
                                    },
                                    |cx, file| select(cx, file.path.clone()),
                                );
                            })
                            .height(Pixels(CONTROL_H * 18.))
                            .width(Percentage(100.));
                        });
                    });
                },
            );
        });
    });
}
