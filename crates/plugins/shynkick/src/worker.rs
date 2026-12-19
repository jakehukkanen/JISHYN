use crate::params::ShynkickParams;
use jishyn_dsp::{
    ConvolutionBank, FxEngineSwapQueue, SampleSwapQueue, decode_wav_file, resolve_sample_path,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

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
    ) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let handle = thread::Builder::new()
            .name("shynkick-loader".into())
            .spawn(move || {
                let root = std::env::home_dir().map(|p| p.join("Documents/JISHYN/Samples"));
                let mut current: [Option<PathBuf>; 6] = Default::default();
                while !done.load(Ordering::Acquire) {
                    fx.drain_garbage();
                    conv.drain_garbage();
                    samples.drain_garbage();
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
