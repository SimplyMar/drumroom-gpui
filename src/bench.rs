//! Wall-clock frame cadence with identical muted, clocked 48 kHz demo rendering.
use crate::audio::{OutputBus, Transport, output_renderer};
use std::{
    sync::{Arc, atomic::Ordering::Relaxed},
    time::{Duration, Instant},
};
pub struct Run {
    start: Instant,
    prev: Instant,
    frames: Vec<f64>,
    state: Arc<Transport>,
    base: Option<f64>,
    done: bool,
}
fn cpu() -> f64 {
    use windows_sys::Win32::{Foundation::FILETIME, System::Threading::*};
    let [mut c, mut e, mut k, mut u] = [FILETIME::default(); 4];
    // SAFETY: current process pseudo-handle and four writable FILETIMEs.
    unsafe {
        GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
    }
    let ticks = |v: FILETIME| ((v.dwHighDateTime as u64) << 32) + v.dwLowDateTime as u64;
    (ticks(k) + ticks(u)) as f64 / 1e7
}
impl Run {
    pub fn new(state: Arc<Transport>) -> Self {
        let t = state.clone();
        std::thread::spawn(move || {
            let mut draw = output_renderer::<f32>(2, 48000, t.clone(), OutputBus::Main);
            let mut block = [0.; 960];
            let mut next = Instant::now();
            while t.playing.load(Relaxed) {
                draw(&mut block);
                next += Duration::from_millis(10);
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        });
        Self {
            start: Instant::now(),
            prev: Instant::now(),
            frames: vec![],
            state,
            base: None,
            done: false,
        }
    }
    pub fn frame(&mut self) -> bool {
        if self.done {
            return true;
        }
        let now = Instant::now();
        if self.base.is_none() {
            if self.start.elapsed().as_secs_f64() > 2. {
                self.start = now;
                self.prev = now;
                self.base = Some(cpu());
            }
            return false;
        }
        self.frames.push((now - self.prev).as_secs_f64() * 1000.);
        self.prev = now;
        let elapsed = (now - self.start).as_secs_f64();
        if elapsed < 8. {
            return false;
        }
        let used = cpu() - self.base.unwrap();
        self.frames.sort_by(f64::total_cmp);
        let n = self.frames.len();
        let mut memory =
            windows_sys::Win32::System::ProcessStatus::PROCESS_MEMORY_COUNTERS::default();
        unsafe {
            windows_sys::Win32::System::ProcessStatus::GetProcessMemoryInfo(
                windows_sys::Win32::System::Threading::GetCurrentProcess(),
                &mut memory,
                std::mem::size_of_val(&memory) as u32,
            );
        }
        let data = serde_json::json!({"ui":if std::env::args().any(|s|s=="--classic"){"egui"}else{"gpui"},"frames":n,"seconds":elapsed,"fps":n as f64/elapsed,"p50_ms":self.frames[n/2],"p95_ms":self.frames[n*95/100],"p99_ms":self.frames[n*99/100],"cpu_one_core_pct":used*100./elapsed,"working_set_mib":memory.WorkingSetSize/1048576,"cursor":self.state.cursor.load(Relaxed)});
        if let Some(file) = std::env::var_os("DRUMROOM_BENCH_LOG") {
            std::fs::write(file, data.to_string()).unwrap();
        }
        self.done = true;
        self.state.playing.store(false, Relaxed);
        true
    }
}
