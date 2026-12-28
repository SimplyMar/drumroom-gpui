//! Shared studio actions and background completion handling.
use super::*;
impl Studio {
    pub(super) fn controller(
        ctx: impl Wake,
        open: Option<Source>,
        demo: bool,
        low_latency: bool,
    ) -> Self {
        let state = Arc::new(Transport::new());
        let (_, audio_events) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let settings = std::fs::read(pipeline::root().join("settings.json"))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        let mut app = Self {
            storage: Default::default(),
            drums: DrumPanel::new(state.live.clone()),
            generation: 0,
            bench: None,
            state,
            stream: None,
            low_latency,
            #[cfg(windows)]
            format: crate::wasapi_output::Format::load(),
            second_output: None,
            second_events: mpsc::channel().1,
            device: "No output connected".into(),
            channels: 0,
            audio_error: None,
            audio_events,
            outputs: None,
            output_scan_pending: false,
            output_menu_open: false,
            tx,
            rx,
            settings,
            project: None,
            library: library::Store::open(
                pipeline::library_root().join("session-library.json"),
                ctx.clone(),
            ),
            next_autosave: Instant::now() + AUTOSAVE_INTERVAL,
            library_error: None,
            show_setlist: false,
            show_songs: false,
            grid_edit: None,
            grid_selected: None,
            url: String::new(),
            link_error: None,
            focus_home: open.is_none() && !demo,
            source: None,
            busy: false,
            progress: None,
            log: Vec::new(),
            error: None,
            notice: String::new(),
            export_path: None,
            track: 0,
            selected: None,
            edit: None,
            drag: None,
            zoom: 1.0,
            offset: 0.0,
            last_view_time: 0.0,
        };
        if std::env::args().any(|a| a == "--bench") {
            app.open_demo();
            app.state.playing.store(true, Relaxed);
            app.bench = Some(crate::bench::Run::new(app.state.clone()));
            return app;
        }
        let preferred: Option<String> = std::fs::read(pipeline::root().join("output-device.json"))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .flatten();
        // Open only the requested backend. An initial exclusive WASAPI
        // stream would briefly claim the same hardware as ASIO4ALL.
        if !std::env::args().any(|a| a == "--shared" || a == "--low-latency")
            && let Ok(data) = std::fs::read(pipeline::root().join("asio.json"))
            && let Ok(Some(name)) = serde_json::from_slice::<Option<String>>(&data)
        {
            app.asio(&ctx, name);
        } else if let Err(error) = audio::requested_output(preferred.as_deref())
            .or_else(|_| audio::requested_output(None))
            .and_then(|output| app.switch_output(&ctx, output))
        {
            app.audio_error = Some(format!("{error:#}"));
        }
        app.scan_outputs(&ctx);
        if let Some(source) = open {
            app.load(&ctx, source);
        } else if demo {
            app.open_demo();
        }
        app
    }

    pub(super) fn switch_output(
        &mut self,
        ctx: &impl Wake,
        output: OutputDevice,
    ) -> anyhow::Result<()> {
        self.reopen_output(ctx, output, 0)
    }

    pub(super) fn reopen_output(
        &mut self,
        ctx: &impl Wake,
        output: OutputDevice,
        failed_frames: u32,
    ) -> anyhow::Result<()> {
        self.state.stop_sound_check();
        if self.low_latency
            && self
                .second_output
                .as_ref()
                .is_some_and(|(name, _)| *name == output.name)
        {
            self.disconnect_second_output();
        }
        #[cfg(windows)]
        if matches!(self.stream, Some(PlaybackStream::Exclusive { .. }))
            && self.device == output.name
        {
            return Ok(());
        }
        let (tx, events) = mpsc::channel();
        let ctx = ctx.clone();
        let report_error = move |error: String| {
            let _ = tx.send(error);
            ctx.request_repaint();
        };
        let playing = self.state.playing.swap(false, Relaxed);
        let opened = (|| -> anyhow::Result<(PlaybackStream, u16, u32)> {
            #[cfg(windows)]
            if self.low_latency {
                match crate::wasapi_output::ExclusiveOutput::open(
                    output.name.clone(),
                    self.state.clone(),
                    OutputBus::Main,
                    self.format,
                    failed_frames,
                    report_error.clone(),
                ) {
                    Ok((stream, frames)) => {
                        self.notice = format!("WASAPI exclusive ({frames} frames)");
                        return Ok((
                            PlaybackStream::Exclusive {
                                _stream: stream,
                                frames,
                            },
                            2,
                            self.format.rate,
                        ));
                    }
                    Err(error) => {
                        self.notice =
                            format!("Exclusive audio unavailable: {error}. Using shared audio.")
                    }
                }
            }
            let (stream, channels, rate) =
                output.open(self.state.clone(), OutputBus::Main, move |error| {
                    report_error(error.to_string())
                })?;
            stream.play()?;
            Ok((PlaybackStream::Shared { _stream: stream }, channels, rate))
        })();
        let (stream, channels, rate) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                self.state.playing.store(playing, Relaxed);
                return Err(error);
            }
        };
        if let Err(error) = self.drums.set_rate(rate) {
            self.state.playing.store(playing, Relaxed);
            return Err(error);
        }
        self.state.live.main_rate.store(rate, Relaxed);
        // Join the old callback before restoring the playhead on the new stream.
        drop(self.stream.replace(stream));
        self.state.seek_to(self.state.cursor.load(Relaxed));
        if self
            .second_output
            .as_ref()
            .is_some_and(|(name, _)| *name == output.name)
        {
            self.disconnect_second_output();
        }
        self.device = output.name;
        self.channels = channels;
        self.audio_error = None;
        self.audio_events = events;
        self.state.playing.store(playing, Relaxed);
        Ok(())
    }

    pub(super) fn switch_second_output(
        &mut self,
        ctx: &impl Wake,
        output: OutputDevice,
    ) -> anyhow::Result<()> {
        let (tx, events) = mpsc::channel();
        let ctx = ctx.clone();
        let report_error = move |error: String| {
            let _ = tx.send(error);
            ctx.request_repaint();
        };
        let (stream, notice) = (|| -> anyhow::Result<_> {
            let mut notice = String::new();
            #[cfg(windows)]
            if self.low_latency {
                match crate::wasapi_output::ExclusiveOutput::open(
                    output.name.clone(),
                    self.state.clone(),
                    OutputBus::Second,
                    self.format,
                    0,
                    report_error.clone(),
                ) {
                    Ok((stream, frames)) => {
                        return Ok((
                            PlaybackStream::Exclusive {
                                _stream: stream,
                                frames,
                            },
                            notice,
                        ));
                    }
                    Err(error) => {
                        notice = format!("Second output is using shared audio: {error}");
                    }
                }
            }
            let (stream, _, _) =
                output.open(self.state.clone(), OutputBus::Second, move |error| {
                    report_error(error.to_string())
                })?;
            stream.play()?;
            Ok((PlaybackStream::Shared { _stream: stream }, notice))
        })()?;
        self.second_output = Some((output.name, stream));
        self.state.live.clear_second();
        self.state.live.second_active.store(true, Relaxed);
        self.second_events = events;
        self.state.set_split(false);
        self.notice = notice;
        Ok(())
    }

    pub(super) fn disconnect_second_output(&mut self) {
        self.state.live.second_active.store(false, Relaxed);
        self.second_output = None;
        self.state.second_peak.store(0, Relaxed);
        self.state.live.clear_second();
    }

    pub(super) fn scan_outputs(&mut self, ctx: &impl Wake) {
        if self.output_scan_pending {
            return;
        }
        self.output_scan_pending = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        thread::spawn(move || {
            let _ = tx.send(Event::Outputs(audio::output_devices()));
            ctx.request_repaint();
        });
    }

    pub(super) fn task(
        &mut self,
        ctx: &impl Wake,
        work: impl FnOnce(&pipeline::Reporter) -> Event + Send + 'static,
    ) {
        self.busy = true;
        self.progress = None;
        self.error = None;
        self.source = None;
        self.notice.clear();
        self.log.clear();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        thread::spawn(move || {
            let (progress_tx, progress_ctx) = (tx.clone(), ctx.clone());
            let result = work(&move |progress| {
                let _ = progress_tx.send(Event::Progress(progress));
                progress_ctx.request_repaint();
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    pub(super) fn load(&mut self, ctx: &impl Wake, source: Source) {
        let retry = source.clone();
        let settings = self.settings;
        self.task(ctx, move |report| {
            Event::Loaded(crate::storage::import(&source, settings, report))
        });
        self.source = Some(retry);
    }

    pub(super) fn open_demo(&mut self) {
        self.save_progress();
        self.install_session(Box::new(crate::demo::session()));
        self.state.mute_mask.store(2, Relaxed);
        self.state.solo_mask.store(0, Relaxed);
        self.state.expanded.store(false, Relaxed);
        self.notice = "Demo ready".into();
    }

    pub(super) fn open_project(&mut self, ctx: &impl Wake) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Open IEM session")
            .add_filter("IEM session", &["iem"])
            .pick_file()
        else {
            return;
        };
        self.open_path(ctx, path);
    }

    pub(super) fn save_progress(&mut self) {
        if let Some(project) = &self.project
            && self.library.data.record(project, self.state.progress())
        {
            self.library.persist();
        }
    }

    pub(super) fn pause_for_load(&mut self) {
        self.state.playing.store(false, Relaxed);
        self.state.stop_sound_check();
        self.save_progress();
    }

    pub(super) fn open_path(&mut self, ctx: &impl Wake, path: PathBuf) {
        self.pause_for_load();
        self.task(ctx, move |report| {
            report(Progress {
                stage: "Opening session",
                line: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                fraction: None,
            });
            Event::Opened(
                project::load(&path).map(|(session, progress, info, notes)| {
                    (Box::new(session), progress, info, notes)
                }),
            )
        });
    }

    pub(super) fn add_to_setlist(&mut self, ctx: &impl Wake) {
        let Some(paths) = rfd::FileDialog::new()
            .set_title("Add saved sessions to setlist")
            .add_filter("IEM session", &["iem"])
            .pick_files()
        else {
            return;
        };
        self.task(ctx, move |_| {
            Event::Setlist(paths.iter().map(|path| project::inspect(path)).collect())
        });
    }

    pub(super) fn save_project(&mut self, ctx: &impl Wake, session: Arc<Session>, save_as: bool) {
        let path = self
            .project
            .as_ref()
            .filter(|_| !save_as)
            .map(|p| p.path.clone())
            .or_else(|| {
                rfd::FileDialog::new()
                    .set_title("Save IEM session")
                    .set_file_name("Session.iem")
                    .add_filter("IEM session", &["iem"])
                    .save_file()
            });
        let Some(mut path) = path else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("iem");
        }
        self.save_progress();
        let progress = self.state.progress();
        let notes = self.state.sequence.load_full();
        self.task(ctx, move |report| {
            report(Progress {
                stage: "Saving session",
                line: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                fraction: None,
            });
            Event::Saved(project::save(
                &path,
                &session,
                progress,
                notes.as_deref().map_or(&[], |n| n.as_slice()),
            ))
        });
    }

    pub(super) fn install_session(&mut self, session: Box<Session>) {
        self.generation += 1;
        self.state.install(Arc::from(session));
        self.source = None;
        self.project = None;
        self.grid_edit = None;
        self.grid_selected = None;
        self.selected = None;
        self.edit = None;
        self.drag = None;
        self.track = 0;
        self.zoom = 1.0;
        self.offset = 0.0;
        self.export_path = None;
    }

    pub(super) fn export(&mut self, ctx: &impl Wake, session: Arc<Session>) {
        let Some(folder) = rfd::FileDialog::new()
            .set_title("Export to Reaper")
            .pick_folder()
        else {
            return;
        };
        self.task(ctx, move |report| {
            Event::Export(export::export(&session, &session.markers, &folder, report))
        });
    }

    pub(super) fn update_markers(
        &mut self,
        ctx: &impl Wake,
        session: Arc<Session>,
        mut markers: Vec<Marker>,
    ) {
        self.selected = None;
        markers.sort_by(|a, b| a.time.total_cmp(&b.time));
        self.task(ctx, move |report| {
            Event::Cues(
                pipeline::render_cues(&session, &markers, report).map(|audio| (markers, audio)),
            )
        });
    }

    pub(super) fn remember_project(&mut self, project: SessionInfo) {
        self.library.data.remember(&project);
        self.library.data.record(&project, self.state.progress());
        self.library.persist();
        self.project = Some(project);
        self.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
    }

    pub(super) fn receive(&mut self, ctx: &impl Wake) {
        if let Some(session) = self.state.session.load().as_ref()
            && let Some(stream) = &session.stream
            && let Some(error) = stream.error.get()
        {
            self.error = Some(error.clone());
        }
        if let Some(error) = self.library.errors.try_iter().last() {
            self.library_error = Some(error);
        }
        while let Ok(event) = self.rx.try_recv() {
            let result = match event {
                Event::Outputs(result) => {
                    self.outputs = Some(result);
                    self.output_scan_pending = false;
                    continue;
                }
                Event::Progress(progress) => {
                    if self.log.len() >= 300 {
                        self.log.remove(0);
                    }
                    self.log
                        .push(format!("{}  {}", progress.stage, progress.line));
                    self.progress = Some(progress);
                    continue;
                }
                Event::Optimized(result) => result.map(|msg| {
                    self.notice = msg;
                    self.storage.refresh(&self.library.data.songs);
                }),
                Event::Loaded(result) => result.map(|song| {
                    self.library.data.songs.retain(|s| s.path != song.path);
                    self.library.data.songs.insert(0, song);
                    if self.storage.open {
                        self.storage.refresh(&self.library.data.songs);
                    }
                    self.library.persist();
                    self.show_songs = true;
                    self.show_setlist = false;
                    self.notice = "Song ready in Songs".into();
                }),
                Event::Opened(result) => result.map(|(session, progress, project, notes)| {
                    self.save_progress();
                    let progress = self.library.data.progress(&project).unwrap_or(progress);
                    let frames = session.frames as u64;
                    self.install_session(session);
                    self.state.restore_progress(progress, frames);
                    self.state.sequence.store(Some(Arc::new(notes)));
                    self.remember_project(project);
                    self.notice = "Saved session opened".into();
                }),
                Event::Saved(result) => result.map(|project| {
                    self.remember_project(project);
                    self.notice = "Session saved".into();
                }),
                Event::Setlist(results) => {
                    let mut error = None;
                    for result in results {
                        match result {
                            Ok(project) => self.library.data.add(project),
                            Err(failure) => {
                                error.get_or_insert(failure);
                            }
                        }
                    }
                    self.library.persist();
                    error.map_or(Ok(()), Err)
                }
                Event::Grid(result) => result.map(|session| {
                    self.state.update_session(session);
                    self.notice = "Click and cues updated · Save session to keep grid edits".into();
                }),
                Event::Cues(result) => result.map(|(markers, audio)| {
                    if let Some(s) = self.state.session.load_full() {
                        let mut updated = (*s).clone();
                        updated.markers = markers;
                        updated.waves[3] = session::wave(&audio);
                        updated.tracks[3] = audio;
                        self.state.update_session(Arc::new(updated));
                    }
                    self.notice = "Markers and cues updated".into();
                }),
                Event::Tempo(result) => result.map(|audio| {
                    self.notice = format!("Practice speed: {}%", audio.percent);
                    self.state.practice_audio.store(Some(Arc::new(audio)));
                }),
                Event::Export(result) => result.map(|path| {
                    self.notice = "Reaper export ready".into();
                    self.export_path = Some(path);
                }),
            };
            self.busy = false;
            self.progress = None;
            self.error = result.err().map(|error| format!("{error:#}"));
        }
        if let Ok(error) = self.second_events.try_recv() {
            self.disconnect_second_output();
            self.notice = format!("Second output disconnected: {error}");
        }
        if let Ok(error) = self.audio_events.try_recv() {
            #[cfg(windows)]
            if let Some(PlaybackStream::Exclusive { frames, .. }) = self.stream.as_ref() {
                let failed = *frames;
                self.stream = None;
                self.low_latency = failed < self.format.rate / 100;
                if audio::requested_output(Some(&self.device))
                    .and_then(|device| self.reopen_output(ctx, device, failed))
                    .is_ok()
                {
                    if matches!(self.stream, Some(PlaybackStream::Shared { .. })) {
                        self.notice = format!("Switched to shared audio: {error}");
                    }
                    return;
                }
            }
            if matches!(self.stream, Some(PlaybackStream::Asio { .. })) {
                self.stream = None;
                let _ = crate::instrument_ui::write_settings("asio.json", &None::<String>);
                if audio::requested_output(None)
                    .and_then(|o| self.switch_output(ctx, o))
                    .is_ok()
                {
                    self.notice = format!("Switched to Windows audio · {error}");
                    return;
                }
            }
            self.state.stop_sound_check();
            self.state.playing.store(false, Relaxed);
            self.stream = None;
            self.state.live.main_rate.store(0, Relaxed);
            self.device = "No output connected".into();
            self.channels = 0;
            self.audio_error = Some(format!("Reconnect via Output → Windows default. {error}"));
        }
    }

    pub(super) fn time(&self, s: &Session) -> f64 {
        self.state.cursor.load(Relaxed) as f64 / f64::from(s.rate)
    }

    pub(super) fn seek(&self, s: &Session, time: f64) {
        self.state
            .seek_to((time.clamp(0.0, s.duration()) * f64::from(s.rate)).round() as u64);
    }

    pub(super) fn play(&self, s: &Session) {
        if self.stream.is_none() || self.audio_error.is_some() {
            return;
        }
        self.state.stop_sound_check();
        if self.state.cursor.load(Relaxed) >= s.frames as u64 {
            self.state.seek_to(0);
        }
        self.state.playing.fetch_xor(true, Relaxed);
    }
}
