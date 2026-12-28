# Drumroom GPUI

Drumroom is a Windows practice studio for drummers. Prepare a drumless backing track in the background, then rehearse with a reference drum stem, a metronome, and an independent mix for two Windows audio outputs.

This is an independent Windows edition based on [Drumroom 0.4.1](https://github.com/SimplyMar/drumroom/tree/5812ead6709f531bbc84b6db9777379d6aae4438). The default interface uses [GPUI](https://github.com/zed-industries/gpui). The installer includes **Drumroom Classic (egui)** for the previous interface, accessible with `--classic`. This edition has its own installer ID, Start menu folder and settings. Opening a previous .iem file works across editions. Use **Save as** to keep an independent copy.

## Install on Windows x64

[Download Drumroom GPUI Setup](https://github.com/SimplyMar/drumroom-gpui/releases/download/v0.5.2/Drumroom-GPUI-Setup-0.5.2-win-x64.exe). Run the single installer under your Windows account. Full setup downloads several GB of AI models, Python packages and media tools. Keep the setup window open until it finishes. An NVIDIA GPU speeds up analysis. Without CUDA the worker uses the CPU. To resume interrupted downloads, run **Drumroom GPUI → Set up or repair local AI** from Start.

Choose **Offline kit and saved sessions** to play immediately without downloading the AI runtime. Open **Drums** and try Kick, Snare and Hi-hat, or choose a MIDI input. The built-in electronic kit supports 22 General MIDI percussion notes, velocity and open hi-hat choking. SSD samples are separate.

**Output → WASAPI** requests WASAPI exclusive stereo at 48 kHz by default. Choose 44.1, 48 or 96 kHz and an automatic or manual main buffer (64, 96, 128, 192, 256, 512 or 1024 frames). Windows controls the format in shared mode. Drumroom checks callbacks before accepting a buffer and falls back to shared audio if exclusive access fails. The status bar shows the duration of one buffer. USB MIDI, drivers and converters add latency. Use wired headphones. Disable exclusive access to share audio with other apps or start with `--shared`.

Select an installed ASIO driver in **Output** to use its first stereo output pair. For ASIO4ALL v2, try 48 kHz at 64 frames. Try 96 or 128 frames if you hear clicks or see overruns. The panel shows the driver's estimated output latency when available. The buffer selector is a request. Check the bottom bar for the negotiated size. Auto uses the preferred ASIO size or probes the minimum WASAPI period and backs off on repeated late callbacks. MMCSS Pro Audio runs on exclusive WASAPI threads. The diagnostics show last callback processing time, late arrivals, deadline overruns and ASIO driver overload/resync signals. These are warning counters, not a measurement of physical pad-to-ear latency. Start with `--shared` to override a saved ASIO choice.

## GPUI controls

- Drag a single audio file or .iem session into the window. Select **Settings** for links, import options and activity. After processing, click a title in Songs.
- Drag the library divider or mixer border to resize. Drag a fader vertically. M and S control mute and solo. Buttons 1 and 2 send to the main and secondary outputs.
- Scroll over a waveform to zoom, drag to scrub, click a section name to jump or drag its mint marker at the top of the timeline to move it. A and B set loop boundaries. **Edit grid** adjusts timing anchors and voice cues.
- In **Drums**, search installed VST3 instruments, play pads or use Learn to remap a MIDI input. The flash follows the latest note. Third-party sound libraries are separate.
- In **Piano roll**, click a cell to toggle a drum event. Right-click to apply the chosen velocity. Each page spans 16 sixteenth notes. Patterns play through the live instrument and are saved with the .iem session. Separate JSON patterns are tied to the original timeline in sample frames. Live instrument audio is not printed into the REAPER stem export.
- From the Start menu use Classic for the exact original workflows. The two interfaces share this edition's project format and library. Run one interface at a time.

## Session storage

Upgrade both Standard (0.4.2+) and GPUI (0.5.1+) before sharing files. Both open v1 and v2 sessions. Older releases cannot read v2. GPUI uses a separate library by default. An empty file named `use-drumroom-library` in the GPUI profile selects Standard's song catalog, audio caches and storage policy while leaving device settings and plug-in state separate. Close the other app before editing a shared library.

Open **Storage** in Standard or the GPUI installer’s **Classic** interface to view individual session sizes and choose how new imports are saved.

- **Original** is the default. Independent checksummed Zstandard blocks preserve all stereo float32 samples. A block omits Minus One only when reconstructing it from bass, vocals and other gives exactly the original bits. A background reader buffers several blocks around playback and the loop start. Export, saving and tempo changes can still use full buffers.
- **Lossless 24-bit** encodes four stems as FLAC after conversion to 24-bit PCM. **Compact** uses lossy stereo Opus at 192 kbps per stem. Both use FFmpeg, store click and cues independently, and decode into memory on open. Saving edits uses Original to avoid repeated lossy encoding.
- **Optimize Existing Library** rewrites legacy library files in Original mode only, checking metadata and every sample before replacing each file. Keep a backup if you still need older app versions. Identical files can share disk blocks via hard links when timestamps match. Saves replace files atomically, keeping subsequent edits independent.
- Repeat imports reuse the same source and analysis settings. Successful new imports can discard the intermediate AI stems. Keeping cached source audio is optional. Personal input files are not removed. Existing source caches are not automatically purged when changing the option.

## Build from source

Build on Windows with the Rust MSVC toolchain.

~~~powershell
cargo build --release --locked
.\target\release\drumroom.exe --demo
~~~

**Pocket Study** is a built-in practice loop. It works offline and uses audio synthesized by Drumroom. Press **Space** to start or pause. Use **M** and **S** on the selected track. The **Drum Reference** track starts muted.

- **Open session** opens a Drumless IEM Studio `.iem` session.
- **+ Audio** takes a local WAV, FLAC, MP3, or a YouTube / YouTube Music link you are authorized to process. The processed session appears in **Songs**. Select its title when you want to switch.
- **Fixed BPM** uses the median interval between detected beats and starts from the first song downbeat. **Follow song** uses the detected beat grid. Use **Edit grid** to correct the timing.
- **Output** selects the main device and an optional second stereo device. When both compatible Realtek names appear, **Use Realtek speakers + headphones** opens the other device alongside the main one.
- Use the **1** and **2** controls on a mixer track to send that track to either or both devices. Both sends start on. Project saves keep the routing and metronome mode.

## Play a drum kit

1. Open **Drums → Sound engine**. The built-in kit works immediately. Drumroom scans the Windows VST3 folders and their subfolders at launch. Use **Rescan** after installing an instrument, **Browse file** for a standalone .vst3 file or **Bundle** for a .vst3 directory.
2. Choose a trusted installed x64 VST3 instrument such as **EZdrummer 3** or **Steven Slate Drums 5**. The plug-in opens its editor. Choose your kit and wait for samples to finish loading. For SSD, open **Create** and double-click a kit. If the library is empty, set **Settings → Base Dir** to SSD5Library. [Slate setup guide](https://support.stevenslatedrums.com/hc/en-us/articles/360043323793-How-to-install-SSD5-5-Free-on-Windows-using-the-Slate-Audio-Center).
3. Click **Save kit** to save immediately. Drumroom also saves when changing instruments or exiting normally. Each module path has its own state. At startup Drumroom restores the last selected instrument once audio is available. After an unclean shutdown, select the instrument manually.
4. Connect the drum module via USB, choose **Drums → Refresh MIDI** and select the input. Try **Kick**, **Snare** or **Hi-hat** to check the instrument independently of the hardware. The live kit gain ranges from mute at −60 dB to +30 dB and starts near −6 dB.
5. In **Drums → Pad mapping · MIDI Learn**, choose the **DDRUM / TDX-18** starting layout or **Reset all** for direct input. Press **Learn**, hit a pad, then choose its destination or enter any note from 0 to 127. Repeat for each articulation. Changes are saved automatically across instruments. Use Learn to match the notes your module actually sends.

### Dual-zone snare and cymbal choke

Open **Drums → Pad mapping · MIDI Learn**. Learn the snare head and select **Snare head (38)**. Learn the rim separately and select **Rimshot (40)** or **Sidestick (37)**. Your module must transmit separate notes for the two zones. The built-in sounds are distinct. Plug-in articulations follow the active kit map.

Map the left crash to 49 and ride to 51. Squeezing a pad that sends polyphonic aftertouch targets that note. Channel aftertouch targets the most recent cymbal on its channel. If a module sends a separate note for the squeeze, learn that input and assign **Choke left crash** or **Choke ride**. Keep the strike assigned to its normal note. **Last choke** shows the most recent target. Ordinary note releases do not choke cymbals.

The host runs one instrument at a time in the Drumroom process and mixes its active audio outputs to stereo. Scanning lists modules without executing them. Effects, 32-bit modules and some multi-instrument bundles may appear but may not work as drum instruments. Third-party plug-ins, sample libraries and licenses are supplied separately.

## Audio processing

The preview can reuse the local Drumless IEM Studio runtime on Windows. For a fresh developer setup, see [the upstream setup instructions](https://github.com/SimplyMar/drumless-iem-studio#build-from-source). The runtime uses FFmpeg and yt-dlp for source ingestion and local models for stem separation and analysis. Its Python/model files and your sessions are stored locally.

Drumroom GPUI starts a separate library at `%LOCALAPPDATA%\Drumroom GPUI`. The existing Drumless IEM Studio app is the upstream project. Older documentation and packaging scripts in this history describe its releases.

## Preview scope

This build covers practice playback, song processing, fixed and song-following click, and routing recorded stems to two devices. Hardware monitoring latency and long-run synchronization across two devices need measurement on the actual setup.

Drum MIDI and audio recording, take and clip editing, and REAPER project import are planned work.

~~~powershell
cargo test --release --locked
.\benchmark.ps1
~~~
