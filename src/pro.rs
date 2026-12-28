//! Device callbacks. Keep UI, file access and driver negotiation off the render path.
use crate::{
    audio::{OutputBus, Transport, output_renderer},
    wasapi_output::Format,
};
use anyhow::{Context, Result, ensure};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64, Ordering::Relaxed},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW,
};

#[derive(Default)]
pub struct Stats {
    pub frames: AtomicU32,
    pub callbacks: AtomicU64,
    pub late: AtomicU64,
    pub overload: AtomicU64,
    pub process_us: AtomicU64,
    pub mmcss: std::sync::atomic::AtomicBool,
}

pub struct Priority(windows_sys::Win32::Foundation::HANDLE);
impl Priority {
    pub fn audio() -> Self {
        let mut id = 0;
        // SAFETY: static NUL terminated task name, valid output index. Lifetime is thread-local.
        Self(unsafe { AvSetMmThreadCharacteristicsW(windows_sys::core::w!("Pro Audio"), &mut id) })
    }
    pub fn active(&self) -> bool {
        !self.0.is_null()
    }
}
impl Drop for Priority {
    fn drop(&mut self) {
        if self.active() {
            unsafe {
                AvRevertMmThreadCharacteristics(self.0);
            }
        }
    }
}

pub struct Asio {
    stop: mpsc::Sender<()>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Drop for Asio {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn drivers() -> Vec<String> {
    maolan_asio::drivers()
        .unwrap_or_default()
        .into_iter()
        .map(|d| d.name)
        .collect()
}

impl Asio {
    pub fn open(
        name: String,
        format: Format,
        transport: Arc<Transport>,
        errors: mpsc::Sender<String>,
    ) -> Result<(Self, u32)> {
        let (ready, rx) = mpsc::channel();
        let (stop, shutdown) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("ASIO owner".into())
            .spawn(move || {
                let result = run(&name, format, transport, &ready, shutdown);
                if let Err(e) = result {
                    let message = format!("{e:#}");
                    if ready.send(Err(message.clone())).is_err() {
                        let _ = errors.send(message);
                    }
                }
            })?;
        let frame = rx
            .recv_timeout(Duration::from_secs(8))
            .context("ASIO driver startup timed out")?
            .map_err(anyhow::Error::msg)?;
        Ok((
            Self {
                stop,
                worker: Some(worker),
            },
            frame,
        ))
    }
}
fn run(
    name: &str,
    format: Format,
    t: Arc<Transport>,
    ready: &mpsc::Sender<Result<u32, String>>,
    shutdown: mpsc::Receiver<()>,
) -> Result<()> {
    use maolan_asio::{Driver, StreamConfig, stream::event as events};
    let info = maolan_asio::drivers()?
        .into_iter()
        .find(|d| d.name == name)
        .context("ASIO driver missing")?;
    let com = maolan_asio::com::initialize().map_err(|e| anyhow::anyhow!("ASIO COM: {e:?}"))?;
    let mut driver = Driver::open(&info, &com)?;
    ensure!(driver.channels()?.1 >= 2, "ASIO requires two outputs");
    let sizes = driver.buffer_sizes()?;
    ensure!(
        sizes.max > 0 && sizes.max <= 1_048_576,
        "Invalid ASIO buffer range"
    );
    let rate = format.rate;
    let config = StreamConfig {
        sample_rate: rate as f64,
        buffer_size: if format.frames == 0 {
            sizes.preferred.max(1) as usize
        } else {
            format.frames as usize
        },
        num_inputs: 0,
        num_outputs: 2,
    };
    let mut block = vec![0f32; sizes.max as usize * 2];
    let mut render = output_renderer::<f32>(2, rate, t.clone(), OutputBus::Main);
    let mut stream = driver.stream(&config, move |mut ctx| {
        let n = ctx.frames();
        if n * 2 > block.len() {
            for ch in 0..2 {
                ctx.output(ch).fill(0.);
            }
            return;
        }
        render(&mut block[..n * 2]);
        for ch in 0..2 {
            for (dst, pair) in ctx.output(ch).iter_mut().zip(block.as_chunks::<2>().0) {
                *dst = pair[ch];
            }
        }
    })?;
    let start = t.stats.callbacks.load(Relaxed);
    stream.start()?;
    let mut before = start;
    let mut last = Instant::now();
    let mut running = false;
    loop {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        // SAFETY: pump only messages dequeued by this COM owner.
        unsafe {
            let mut msg = MSG::default();
            for _ in 0..32 {
                if PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let events = stream.take_events();
        if events & (events::OVERLOAD | events::RESYNC_REQUESTED) != 0 {
            t.stats.overload.fetch_add(1, Relaxed);
        }
        ensure!(
            events
                & (events::RESET_REQUESTED
                    | events::SAMPLE_RATE_CHANGED
                    | events::BUFFER_SIZE_CHANGED)
                == 0,
            "ASIO device changed. Reopen the output."
        );
        let count = t.stats.callbacks.load(Relaxed);
        if count != before {
            before = count;
            last = Instant::now();
        }
        if !running && count.wrapping_sub(start) >= 4 {
            running = true;
            if ready.send(Ok(stream.buffer_size as u32)).is_err() {
                break;
            }
        }
        ensure!(
            last.elapsed() < Duration::from_secs(2),
            "ASIO callbacks stalled"
        );
        if !matches!(
            shutdown.recv_timeout(Duration::from_millis(15)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
    stream.stop()?;
    Ok(())
}
