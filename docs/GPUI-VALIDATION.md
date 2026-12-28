# Drumroom GPUI 0.5.0 validation

## Playback UI benchmark

Run `cargo build --release --locked` followed by `.\benchmark.ps1` on Windows x64. The script starts one process at a time and alternates which interface runs first. Leave the window visible. The [six local samples](benchmark-0.5.0.json) were collected on the same laptop.

| Metric, median of three runs | GPUI | Classic egui |
| --- | ---: | ---: |
| UI updates per second | 164.76 | 164.74 |
| Frame interval, p50 | 6.06 ms | 6.06 ms |
| Frame interval, p95 | 6.26 ms | 6.28 ms |
| Frame interval, p99 | 6.44 ms | 6.48 ms |
| Process CPU, one logical core = 100% | 24.99% | 42.15% |
| Working set at end | 131 MiB | 186 MiB |

Both modes use one release executable and the same Pocket Study demo, 1250 × 760 logical window, four visible tracks, continuous redraw, a two second warmup and eight measured seconds. Audio renders to memory in 480-frame blocks at 48 kHz, without a device, MIDI hardware or VST3. Both interfaces reached roughly 165 updates per second. GPUI used about 41% less process CPU and 30% less resident memory for this workload. CPU is kernel plus user time for the process, including audio. Frame intervals are measured at the entry to the view update. They do not measure display presentation, GPU power, round-trip audio latency or the default idle redraw policy. The interfaces have different layouts. This comparison uses the retained Classic implementation in this build.

## Tests and observations

- Ran `cargo test --release --locked -- --include-ignored --test-threads=1 --nocapture` with local instruments and drivers available. All 29 tests passed after isolating the driver runs and resolving the previous SSD state fixture. Hardware tests are opt-in because they take temporary control of audio devices.
- Realtek ASIO negotiated 544 frames at 48 kHz (11.33 ms). A manual 128-frame request also returned 544. The silent stream test observed 205 callbacks, two late arrivals and no overrun events. Realtek WASAPI exclusive negotiated 256 frames (5.33 ms). The app tries the minimum supported WASAPI period first. Actual latency also includes MIDI, driver and converter delays.
- Tested SSD5 and EZdrummer 3 with synthetic MIDI at 44.1, 48 and 96 kHz, kit state reload, dual-zone notes and cymbal choke decay. Opened both plug-in editors in the installed GPUI application. The live kit gain was left at its default.
- Tested timing within an audio block, loop boundaries, seek, mixed output rates, overflow, solo/mute, routing, sound check, grid edits, zoom paging, pattern validation and .iem persistence. Manually verified the GPUI stem view, 4× zoom, adding a kick in the piano roll and undo.
- Tested the offline installer on a separate path, opened a pre-existing 0.4.1 library session, upgraded the test installation to full mode and verified model provisioning. No existing Drumroom installation or session was upgraded in place.

## Scope

The native interface handles the principal practice and editing workflows. Classic retains the previous egui layout and controls. A complete equivalence audit across every keyboard, file dialog, plug-in and peripheral has not been performed. Physical pad response, simultaneous long-run playback on two hardware outputs and end-to-end latency need hardware measurement. The MIDI editor is for drum steps with velocities. It does not record external MIDI or render live VST3 audio into the stem export.
The installed worker also processed a synthetic pulse fixture on CUDA, detected 52 beats and exported seven aligned WAV files and a REAPER project. The test installation uninstalled successfully.
