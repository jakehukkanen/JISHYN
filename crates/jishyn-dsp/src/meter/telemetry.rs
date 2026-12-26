pub use super::loudness::Levels;
use std::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, AtomicU8, Ordering::*},
};

pub struct MeterSnapshot {
    pub spectrum: [[f32; 320]; 3],
    pub peaks: [[f32; 320]; 2],
    pub wave: [[[f32; 2]; 640]; 4],
    pub hold: [[[f32; 2]; 640]; 2],
    pub points: [[[f32; 2]; 512]; 2],
    pub correlation: f32,
    pub levels: Levels,
    pub span_ms: f32,
    pub samples: usize,
    pub frame: u64,
}
impl Default for MeterSnapshot {
    fn default() -> Self {
        Self {
            spectrum: [[-150.; 320]; 3],
            peaks: [[-150.; 320]; 2],
            wave: [[[0.; 2]; 640]; 4],
            hold: [[[0.; 2]; 640]; 2],
            points: [[[0.; 2]; 512]; 2],
            correlation: 0.,
            levels: Levels::default(),
            span_ms: 20.,
            samples: 640,
            frame: 0,
        }
    }
}

pub type MeterTelemetry = TripleBuffer<MeterSnapshot>;
pub struct TripleBuffer<T> {
    slots: [Box<UnsafeCell<T>>; 3],
    ready: AtomicU8,
    front: AtomicU8,
    pub reset_loudness: AtomicBool,
    pub reset_peaks: AtomicBool,
    pub reset_clips: AtomicBool,
}
const DIRTY: u8 = 4;
// SAFETY: the sole producer owns back (initially 2). A reader takes exclusive
// ownership of front via swap. Only the ready slot can change hands, via
// acquire/release exchanges after the previous owner's borrow ends.
unsafe impl<T: Send + Sync> Sync for TripleBuffer<T> {}
impl<T: Default> Default for TripleBuffer<T> {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| Box::default()),
            ready: AtomicU8::new(1),
            front: AtomicU8::new(0),
            reset_loudness: false.into(),
            reset_peaks: false.into(),
            reset_clips: false.into(),
        }
    }
}
impl<T> TripleBuffer<T> {
    pub(super) fn publish(&self, back: &mut u8, write: impl FnOnce(&mut T)) {
        // SAFETY: private to MeterEngine, which never shares its producer index.
        write(unsafe { &mut *self.slots[*back as usize].get() });
        *back = self.ready.swap(*back | DIRTY, AcqRel) & 3;
    }
    pub fn read(&self, draw: impl FnOnce(&T)) {
        let mut i = self.front.swap(255, AcqRel);
        if i == 255 {
            return;
        }
        if self.ready.load(Acquire) & DIRTY != 0 {
            i = self.ready.swap(i, AcqRel) & 3;
        }
        // SAFETY: front is unavailable to other readers and the producer until released.
        draw(unsafe { &*self.slots[i as usize].get() });
        self.front.store(i, Release);
    }
    pub fn reset(&self) {
        self.reset_loudness.store(true, Release);
        self.reset_peaks.store(true, Release);
    }
}
