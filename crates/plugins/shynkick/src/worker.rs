use crate::params::ShynkickParams;
use jishyn_dsp::{
    ConvolutionBank, FxEngineSwapQueue, ReferenceAnalysis, SampleSwapQueue, analyze_reference_wav,
    decode_wav_file, resolve_sample_path,
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering},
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
    workspace: Mutex<Workspace>,
    pub audition: AtomicBool,
    pub mode: AtomicUsize,
    pub trace: AtomicBool,
    pub offset_tenths: AtomicI32,
    pub gain_tenths: AtomicI32,
    #[cfg(target_os = "linux")]
    pub drop_bounds: Mutex<[i32; 4]>,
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
            "Drop Ref WAV".into()
        }
    }
    pub fn gain(&self) -> f32 {
        nih_plug::util::db_to_gain(self.gain_tenths.load(Ordering::Relaxed) as f32 / 10.)
    }
    pub fn offset(&self) -> f32 {
        self.offset_tenths.load(Ordering::Relaxed) as f32 / 10.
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
    ) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let handle = thread::Builder::new()
            .name("shynkick-loader".into())
            .spawn(move || {
                let root = std::env::home_dir().map(|p| p.join("Documents/JISHYN/Samples"));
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
                    let paths = params.sample_paths.lock().unwrap().clone();
                    for (i, path) in paths.into_iter().enumerate() {
                        if current[i].as_ref() == Some(&path) {
                            continue;
                        }
                        let sample = root
                            .as_ref()
                            .filter(|_| !path.as_os_str().is_empty())
                            .and_then(|root| resolve_sample_path(root, &path))
                            .and_then(|file| decode_wav_file(&file, None).ok())
                            .map(Arc::new);
                        if samples.enqueue(i, sample).is_ok() {
                            current[i] = Some(path);
                        }
                    }
                    thread::park_timeout(Duration::from_millis(5));
                }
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
