use crate::config::ShynkickConfig;
use crate::params::ShynkickParams;
use crate::presets::ShynkickPreset;
use jishyn_dsp::{
    ConvolutionBank, FxEngineSwapQueue, ReferenceAnalysis, SampleFolderNode, SampleLibraryIndex,
    SampleSwapQueue, analyze_reference_wav, decode_wav_file,
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Default)]
struct Workspace {
    path: Option<PathBuf>,
    revision: u64,
    loaded: Option<Arc<ReferenceAnalysis>>,
    error: bool,
}

/// Editor and loader share the workspace. Audio only reads the atomics.
#[derive(Default)]
pub struct ReferenceSession {
    pub drop_hover: AtomicBool,
    pub picking: Arc<AtomicBool>,
    workspace: Mutex<Workspace>,
    pub audition: AtomicBool,
    pub mode: AtomicUsize,
    pub trace: AtomicBool,
    pub offset_tenths: AtomicI32,
    pub gain_tenths: AtomicI32,
    #[cfg(target_os = "linux")]
    pub drop_bounds: Mutex<[[i32; 4]; 2]>,
}
impl ReferenceSession {
    pub fn request(&self, path: Option<PathBuf>) {
        let mut w = self.workspace.lock().unwrap();
        w.path = path;
        w.revision += 1;
        w.error = false;
        w.loaded = None;
        self.audition.store(false, Ordering::Release);
    }
    pub fn loaded(&self) -> Option<Arc<ReferenceAnalysis>> {
        self.workspace.lock().unwrap().loaded.clone()
    }
    pub fn label(&self) -> String {
        let w = self.workspace.lock().unwrap();
        if w.error {
            return "Invalid WAV".into();
        }
        if let Some(r) = &w.loaded {
            return r.sample.source_name.chars().take(14).collect();
        }
        if w.path.is_some() {
            "Loading…".into()
        } else {
            "DROP REF WAV".into()
        }
    }
    pub fn gain(&self) -> f32 {
        nih_plug::util::db_to_gain(self.gain_tenths.load(Ordering::Relaxed) as f32 / 10.)
    }
    pub fn offset(&self) -> f32 {
        self.offset_tenths.load(Ordering::Relaxed) as f32 / 10.
    }
}
/// Acquired before spawning so even a failed spawn releases the flag.
pub struct DialogGuard(Arc<AtomicBool>);
impl DialogGuard {
    pub fn acquire(flag: &Arc<AtomicBool>) -> Option<Self> {
        (!flag.swap(true, Ordering::AcqRel)).then(|| Self(flag.clone()))
    }
}
impl Drop for DialogGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Default)]
pub struct EditorState {
    generation: u64,
    baseline: Option<ShynkickPreset>,
    dialog_open: Arc<AtomicBool>,
    // Keep the dialog reserved until the UI consumes or discards the result.
    pending: Option<(DialogGuard, bool, ShynkickPreset)>,
}
impl EditorState {
    pub fn open(&mut self) -> (u64, Option<ShynkickPreset>) {
        self.generation = self.generation.wrapping_add(1);
        self.pending = None;
        // A late worker can only release the previous editor's flag.
        self.dialog_open = Arc::default();
        (self.generation, self.baseline.take())
    }
    pub fn close(&mut self, generation: u64, baseline: &ShynkickPreset) {
        if self.generation == generation {
            self.generation = self.generation.wrapping_add(1);
            self.pending = None;
            self.baseline = Some(baseline.clone());
        }
    }
    pub fn begin(&self, generation: u64) -> Option<DialogGuard> {
        if self.generation != generation {
            return None;
        }
        DialogGuard::acquire(&self.dialog_open)
    }
    pub fn complete(
        &mut self,
        generation: u64,
        guard: DialogGuard,
        saved: bool,
        preset: ShynkickPreset,
    ) -> bool {
        if self.generation != generation {
            return false;
        }
        self.pending = Some((guard, saved, preset));
        true
    }
    pub fn take(&mut self, generation: u64) -> Option<(bool, ShynkickPreset)> {
        if self.generation != generation {
            return None;
        }
        self.pending
            .take()
            .map(|(_, saved, preset)| (saved, preset))
    }
}

pub struct Library {
    pub editor: Mutex<EditorState>,
    pub dialog_rev: AtomicUsize,
    pub config: Mutex<ShynkickConfig>,
    pub index: Mutex<Option<Arc<SampleLibraryIndex>>>,
    pub status: Mutex<String>,
    pub scan: AtomicBool,
    dirty: AtomicBool,
    pub browse: AtomicBool,
    pub preview: Mutex<Option<usize>>,
    pub export: Mutex<Option<bool>>,
    pub tempo: AtomicU32,
}
impl Library {
    pub fn new(config: ShynkickConfig) -> Self {
        Self {
            config: Mutex::new(config),
            editor: Default::default(),
            dialog_rev: Default::default(),
            index: Default::default(),
            status: Mutex::new("Scanning...".into()),
            scan: AtomicBool::new(true),
            dirty: Default::default(),
            browse: Default::default(),
            preview: Default::default(),
            export: Default::default(),
            tempo: AtomicU32::new(120f32.to_bits()),
        }
    }
    pub fn update(&self, f: impl FnOnce(&mut ShynkickConfig)) {
        f(&mut self.config.lock().unwrap());
        self.dirty.store(true, Ordering::Release);
    }
    fn scan_root(&self, root: Option<&std::path::Path>) {
        fn count(node: &SampleFolderNode) -> usize {
            1 + node.folders.iter().map(count).sum::<usize>()
        }
        *self.status.lock().unwrap() = "Scanning...".into();
        let index = root
            .and_then(|r| SampleLibraryIndex::scan(r).ok())
            .map(Arc::new);
        let status = match &index {
            Some(i) => format!(
                "{} samples indexed across {} folders",
                i.entries.len(),
                count(&i.tree)
            ),
            None => "Select a readable sample folder".into(),
        };
        *self.index.lock().unwrap() = index;
        *self.status.lock().unwrap() = status;
    }
    fn save(&self) {
        if self.dirty.swap(false, Ordering::AcqRel) {
            let config = self.config.lock().unwrap().clone();
            if config.save().is_err() {
                *self.status.lock().unwrap() = "Could not save settings".into();
            }
        }
    }
}
pub struct FxProvisionWorker {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}
impl FxProvisionWorker {
    pub fn spawn(
        params: Arc<ShynkickParams>,
        fx: Arc<FxEngineSwapQueue>,
        samples: Arc<SampleSwapQueue>,
        conv: Arc<ConvolutionBank>,
        reference: Arc<ReferenceSession>,
        queue: Arc<SampleSwapQueue<ReferenceAnalysis>>,
        library: Arc<Library>,
        audition: Arc<AtomicBool>,
        wave: Arc<arc_swap::ArcSwap<crate::editor::mseg_canvas::Wave>>,
    ) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let handle = thread::Builder::new()
            .name("shynkick-loader".into())
            .spawn(move || {
                let mut job: Option<JoinHandle<()>> = None;
                let mut root = None;
                let mut loaded: [Option<Arc<jishyn_dsp::LoadedSample>>; 6] = Default::default();
                let mut preview = None;
                let mut previous = None;
                let mut next_preview = std::time::Instant::now();
                let mut sample_revision = 0_u64;
                let mut engine = jishyn_dsp::ShynkickEngine::default();
                library.scan.store(true, Ordering::Release);
                let mut embedded: [Option<Arc<String>>; 6] = Default::default();
                let mut current: [Option<PathBuf>; 6] = Default::default();
                let mut revision = None;
                let mut pending = None;
                let sr = f32::from_bits(params.rate.load(Ordering::Relaxed)) as u32;
                while !done.load(Ordering::Acquire) {
                    fx.drain_garbage();
                    conv.drain_garbage();
                    samples.drain_garbage();
                    queue.drain_garbage();
                    let request = {
                        let w = reference.workspace.lock().unwrap();
                        (Some(w.revision) != revision).then(|| (w.revision, w.path.clone()))
                    };
                    if let Some((id, path)) = request {
                        let analysis = path
                            .as_ref()
                            .and_then(|path| analyze_reference_wav(path, sr).ok())
                            .map(Arc::new);
                        pending = Some((id, analysis));
                        revision = Some(id);
                    }
                    if let Some((id, analysis)) = pending.take() {
                        let mut w = reference.workspace.lock().unwrap();
                        if w.revision == id {
                            if queue.enqueue(0, analysis.clone()).is_ok() {
                                w.error = w.path.is_some() && analysis.is_none();
                                w.loaded = analysis;
                            } else {
                                pending = Some((id, analysis));
                            }
                        }
                    }
                    for (bus, (lane, mask)) in params
                        .routing
                        .rack_order()
                        .into_iter()
                        .zip(fx.take_provision_masks())
                        .enumerate()
                    {
                        for (i, slot) in lane.slots.iter().enumerate() {
                            if mask & (1 << i) != 0 {
                                fx.provision_slot(
                                    bus,
                                    i,
                                    slot.fx_type.value().into(),
                                    slot.stack.value().clamp(1, 4) as usize,
                                );
                            }
                        }
                    }
                    // The persisted paths double as requests from the editor and host state restore.
                    library.save();
                    if library.scan.swap(false, Ordering::AcqRel) {
                        root = library.config.lock().unwrap().root();
                        library.scan_root(root.as_deref());
                        current = Default::default();
                    }
                    if let Some(i) = library.preview.lock().unwrap().take() {
                        preview = Some(i);
                    }
                    let index = library.index.lock().unwrap().clone();
                    let wav = params.embedded.lock().unwrap().clone();
                    let paths = params.sample_paths.lock().unwrap().clone();
                    for (i, path) in paths.into_iter().enumerate() {
                        if current[i].as_ref() == Some(&path)
                            && match (&embedded[i], &wav[i]) {
                                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                                (None, None) => true,
                                _ => false,
                            }
                        {
                            continue;
                        }
                        current[i] = None;
                        let sample = wav[i]
                            .as_ref()
                            .and_then(|s| crate::presets::decode(&path, s))
                            .or_else(|| {
                                root.as_ref()
                                    .filter(|_| !path.as_os_str().is_empty())
                                    .and_then(|root| {
                                        index.as_ref()?.resolve_sample_path(root, &path)
                                    })
                                    .and_then(|file| decode_wav_file(&file, None).ok())
                            })
                            .map(Arc::new);
                        if samples.enqueue(i, sample.clone()).is_ok() {
                            loaded[i] = sample;
                            sample_revision += 1;
                            embedded[i] = wav[i].clone();
                            current[i] = Some(path);
                        }
                    }
                    if std::time::Instant::now() >= next_preview {
                        next_preview = std::time::Instant::now() + Duration::from_millis(16);
                        let bank = params.mseg_bank.reader.shared_snapshot();
                        let state = (
                            params.snapshot(),
                            params.out_gain.value(),
                            params.audition_vel.value(),
                            sample_revision,
                        );
                        if !previous.as_ref().is_some_and(|(old, curves)| {
                            *old == state && Arc::ptr_eq(curves, &bank)
                        }) {
                            engine.params = state.0;
                            engine.set_sample_rate(48000.);
                            let queue = engine.sample_queue();
                            for (i, sample) in loaded.iter().enumerate() {
                                // The private queue holds 16 commands and each trigger drains all six.
                                queue
                                    .enqueue(i, sample.clone())
                                    .expect("preview sample queue");
                            }
                            engine.trigger(state.0.layers[0].root_midi, state.2, &bank);
                            // Release samples displaced by this trigger before the worker goes idle.
                            queue.drain_garbage();
                            let len = state.0.global_len_ms.min(2000.);
                            let frames = (len * 48.).round() as usize;
                            let gain = nih_plug::util::db_to_gain(state.1);
                            let mut hit = crate::editor::mseg_canvas::Wave::new(
                                len,
                                frames,
                                wave.load().revision + 1,
                            );
                            // Sum the dry buses before the host-rate FX rack.
                            for i in 0..frames {
                                let mut frame = [0.; 2];
                                for [l, r] in engine.process_sample() {
                                    frame[0] += l * gain;
                                    frame[1] += r * gain;
                                }
                                hit.push(i, frames, frame);
                            }
                            wave.store(Arc::new(hit));
                            previous = Some((state, bank));
                        }
                    }
                    if let Some(i) = preview
                        && current[i].is_some()
                    {
                        if loaded[i].is_some() {
                            audition.store(true, Ordering::Release);
                        }
                        preview = None;
                    }
                    if job.as_ref().is_some_and(JoinHandle::is_finished) {
                        let _ = job.take().unwrap().join();
                    }
                    if job.is_none() && library.browse.swap(false, Ordering::AcqRel) {
                        let library = library.clone();
                        job = Some(thread::spawn(move || {
                            if let Some(path) = rfd::FileDialog::new().pick_folder() {
                                library.update(|c| c.sample_root_dir = Some(path));
                                library.scan.store(true, Ordering::Release);
                            }
                        }));
                    }
                    if job.is_none()
                        && current
                            .iter()
                            .zip(params.sample_paths.lock().unwrap().iter())
                            .all(|(a, b)| a.as_ref() == Some(b))
                    {
                        let request = library.export.lock().unwrap().take();
                        if let Some(drag) = request {
                            let config = library.config.lock().unwrap().clone();
                            let tempo = f32::from_bits(library.tempo.load(Ordering::Relaxed));
                            let params = params.clone();
                            let samples = loaded.clone();
                            let library = library.clone();
                            job = Some(thread::spawn(move || {
                                if export_hit(params, &samples, config, tempo, drag).is_err() {
                                    *library.status.lock().unwrap() = "Export failed".into();
                                }
                            }));
                        }
                    }
                    thread::park_timeout(Duration::from_millis(5));
                }
                if let Some(job) = job {
                    let _ = job.join();
                }
                library.save();
            })?;
        Ok(Self {
            stop,
            handle: Some(handle),
        })
    }
}
impl Drop for FxProvisionWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            h.thread().unpark();
            let _ = h.join();
        }
    }
}

fn export_hit(
    params: Arc<ShynkickParams>,
    samples: &[Option<Arc<jishyn_dsp::LoadedSample>>; 6],
    config: ShynkickConfig,
    tempo: f32,
    drag: bool,
) -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!(
        "shynkick-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let name = params.preset_name.lock().unwrap().clone();
    let path = crate::export::render_offline_wav(&dir, &name, params, samples, &config, tempo)?;
    #[cfg(target_os = "linux")]
    if drag && crate::editor::x11_drop::drag_file(&path).unwrap_or(false) {
        return Ok(());
    }
    let _ = drag;
    if let Some(dest) = rfd::FileDialog::new()
        .add_filter("WAV", &["wav"])
        .set_file_name(path.file_name().unwrap().to_string_lossy())
        .save_file()
    {
        std::fs::copy(&path, dest).map_err(|e| e.to_string())?;
    }
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_dir(dir);
    Ok(())
}

#[test]
fn dialog_guard_releases_on_unwind() {
    let flag = Arc::default();
    let guard = DialogGuard::acquire(&flag).unwrap();
    assert!(DialogGuard::acquire(&flag).is_none());
    let result = std::thread::spawn(move || {
        let _guard = guard;
        panic!("simulated dialog failure");
    })
    .join();
    assert!(result.is_err());
    assert!(DialogGuard::acquire(&flag).is_some());
}

#[test]
fn preset_dialog_handoff_is_scoped_to_one_editor() {
    let preset = ShynkickPreset::capture(&ShynkickParams::default());
    let mut state = EditorState::default();
    let (first, _) = state.open();
    let guard = state.begin(first).unwrap();
    assert!(state.complete(first, guard, false, preset.clone()));
    assert!(state.begin(first).is_none());
    state.close(first, &preset);
    let (second, _) = state.open();
    assert!(state.take(second).is_none());
    let late = state.begin(second).unwrap();
    state.close(second, &preset);
    let (current, _) = state.open();
    let guard = state.begin(current).unwrap();
    assert!(state.complete(current, guard, true, preset.clone()));
    assert!(!state.complete(second, late, false, preset.clone()));
    state.close(second, &preset);
    assert!(state.begin(current).is_none());
    assert!(state.take(second).is_none());
    assert!(state.take(current).unwrap().0);
    assert!(state.begin(current).is_some());
}
