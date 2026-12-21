//! The loading screen while the resources load (`Loading`), the window's app before the game
//! takes over (`App`), and the checks a start makes first: missing or damaged prepared files,
//! an unclean last exit, a fullscreen the window system could not show.
use super::*;
#[cfg(target_os = "ios")]
use winit::platform::ios::WindowExtIOS;
#[path = "loading_screen/app_hook.rs"]
pub(in crate::game) mod app_hook;
use app_hook::GameApp;

/// The window system ended the event loop with a failure (on Linux, a compositor dropping the
/// connection after a protocol error) while fullscreen was on: the next start opens windowed, so a
/// fullscreen the system can't show doesn't crash every launch (#2904).
pub(super) fn leave_fullscreen_after(
    result: &std::result::Result<(), EventLoopError>,
    settings: &mut Settings,
) {
    if matches!(result, Err(EventLoopError::ExitFailure(_))) && settings.fullscreen {
        settings.fullscreen = false;
        settings.save(&Game::options_path());
        log::warn!(
            "the window system closed the game in fullscreen; the next start opens windowed"
        );
    }
}

pub(super) fn run_event_loop(mut game: Game<'_>) -> Result<()> {
    if game.options.headless {
        // No display to open winit's loop on: the game's own loop.
        game.run_headless();
        // narrator::start ran for it too (options.txt's narrator setting).
        narrator::stop();
        let result = write_report(&game).and_then(|()| game.error.take().map_or(Ok(()), Err));
        if game.options.is_client_start() {
            game.native_client_stopped();
            game.native_game_shutting_down();
        }
        return result;
    }
    let mut app = app_hook::app_for(game);
    let result = EventLoop::new()?.run_app(&mut BigStack(&mut *app));
    game = app.into_game();
    narrator::stop();
    leave_fullscreen_after(&result, &mut game.settings);
    let result = result
        .map_err(Into::into)
        .and_then(|()| write_report(&game))
        .and_then(|()| game.error.take().map_or(Ok(()), Err));
    if game.options.is_client_start() {
        game.native_client_stopped();
        game.native_game_shutting_down();
    }
    result
}

/// The loading screen's state while the worker loads the resources.
pub(super) struct Loading {
    pub(super) window: Option<Arc<Window>>,
    pub(super) renderer: Option<Renderer>,
    /// The boot screen's atlas, until the pack's GUI atlas replaces it.
    pub(super) boot: horizon_client::hud::HudAtlas,
    pub(super) gui: Option<UiResources>,
    #[cfg(target_os = "ios")]
    pub(super) boot_renderer: Option<
        std::sync::mpsc::Receiver<std::result::Result<Renderer, String>>,
    >,
    pub(super) settings: Settings,
    pub(super) fullscreen: horizon_client::window::FullscreenState,
    pub(super) video_modes: horizon_client::window::VideoModeList,
    pub(super) options: Option<Options>,
    pub(super) vanilla_root: PathBuf,
    pub(super) pack_error: Option<String>,
    pub(super) started: Instant,
    pub(super) panorama_rotation: horizon_client::gfx::panorama::Rotation,
    pub(super) progress: Progress,
    pub(super) receiver: Receiver<LoaderMsg>,
    pub(super) loaded: Option<std::result::Result<Loaded, String>>,
    /// The loader's `Done` arrived: its channel closing afterwards is expected.
    pub(super) delivered: bool,
    pub(super) handle: Option<JoinHandle<()>>,
    pub(super) shown: bool,
    /// When the menu bundle arrived (`set_ui`), and whether a title frame with
    /// it was presented since: the world renderer waits for that frame
    /// (`ready_for_handoff`).
    pub(super) ui_at: Option<Instant>,
    pub(super) title_drawn: bool,
    pub(super) menu: startup_menu::StartupMenu,
    pub(super) touch_mouse: horizon_client_input::touch::TouchMouse,
    pub(super) error: Option<Box<dyn std::error::Error>>,
}
/// How long the handoff waits for the first title frame before building the
/// world renderer anyway (a hidden window may never be asked to redraw).
pub(super) const TITLE_FRAME_WAIT: Duration = Duration::from_secs(1);
impl Loading {
    fn show_startup_console(&self) -> bool {
        cfg!(target_os = "ios")
            && self.menu.pending.is_none()
            && self.options.as_ref().is_some_and(|options| !options.offscreen)
    }

    /// The world renderer is built on the main thread, so building it before
    /// the title is on the screen holds the title back by that build. Wait for
    /// one title frame first, unless a world is waiting to open.
    pub(super) fn ready_for_handoff(&self) -> bool {
        self.title_drawn
            || (self.show_startup_console() && self.shown)
            || self.menu.pending.is_some()
            || self.ui_at.is_none_or(|at| at.elapsed() >= TITLE_FRAME_WAIT)
    }
    pub(super) fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        // The Window constructor: created fullscreen when options.txt or --fullscreen says so.
        let fullscreen =
            self.settings.fullscreen || self.options.as_ref().is_some_and(|o| o.fullscreen);
        let size = self
            .options
            .as_ref()
            .map_or([1280, 720], |o| o.window_size)
            .map(f64::from);
        self.fullscreen = horizon_client::window::FullscreenState::new(fullscreen);
        let attributes =
            horizon_client::window::with_icon(Window::default_attributes().with_title("Horizon"));
        // Wayland names the window by its app id, which the horizon.desktop entry matches.
        #[cfg(target_os = "linux")]
        let attributes = winit::platform::wayland::WindowAttributesExtWayland::with_name(
            attributes, "horizon", "horizon",
        );
        // `--offscreen` renders into a texture: its window would only show white.
        let window_step = startup::step("window.create");
        let window = match event_loop.create_window(
            window_size(attributes, size)
                .with_fullscreen(fullscreen.then_some(winit::window::Fullscreen::Borderless(None)))
                .with_visible(!self.options.as_ref().is_some_and(|o| o.offscreen)),
        ) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.error = Some(e.into());
                event_loop.exit();
                return;
            }
        };
        horizon_client::window::settle_created_fullscreen(&window, fullscreen);
        #[cfg(target_os = "windows")]
        if let Some(hwnd) = hwnd(&window) {
            horizon_threads::system_menu::suppress(hwnd);
        }
        drop(window_step);
        #[cfg(target_os = "ios")]
        {
            let offscreen = self.options.as_ref().is_some_and(|o| o.offscreen);
            self.window = Some(window.clone());
            if !offscreen {
                self.update_boot_console();
            }
            let (sender, receiver) =
                std::sync::mpsc::channel::<std::result::Result<Renderer, String>>();
            self.boot_renderer = Some(receiver);
            let api = self.settings.horizon.effective_api();
            let rays = shader_packs::picked_pack_shape(&self.settings).ray_tracing;
            let ray_tracing = self.settings.horizon.ray_tracing;
            std::thread::spawn(move || {
                let boot_step = startup::step("renderer.boot");
                let result = loading_renderer(
                    window,
                    offscreen,
                    None,
                    None,
                    None,
                    api,
                    rays,
                    ray_tracing,
                )
                .map_err(|error| error.to_string());
                drop(boot_step);
                let _ = sender.send(result);
            });
            return;
        }
        #[cfg(not(target_os = "ios"))]
        {
            // The renderer takes seconds to build and winit's window sits white
            // until the first frame presents, so paint the boot screen on it and
            // keep repainting it as the console's lines arrive; the wgpu frames
            // redraw the same design when they start. GDI is unsafe:
            // horizon-threads holds it (this crate forbids unsafe code).
            #[cfg(target_os = "windows")]
            // In the fonts given to `menu_style`; with none, the window stays as it is.
            let boot_paint_stop = hwnd(&window)
                .zip(horizon_client::menu_style::get().fonts)
                .map(|(hwnd, fonts)| {
                    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                    let repaint_stop = stop.clone();
                    std::thread::spawn(move || {
                        while !repaint_stop.load(std::sync::atomic::Ordering::Relaxed) {
                            horizon_threads::boot_paint::paint(
                                hwnd,
                                fonts.semibold,
                                fonts.mono,
                                &horizon_client::logging::recent_lines(),
                            );
                            std::thread::sleep(std::time::Duration::from_millis(300));
                        }
                    });
                    stop
                });
            let offscreen = self.options.as_ref().is_some_and(|o| o.offscreen);
            let boot_step = startup::step("renderer.boot");
            match loading_renderer(
                window.clone(),
                offscreen,
                Some(&self.boot),
                None,
                None,
                self.settings.horizon.effective_api(),
                shader_packs::picked_pack_shape(&self.settings).ray_tracing,
                self.settings.horizon.ray_tracing,
            ) {
                Ok(r) => self.renderer = Some(r),
                Err(e) => {
                    #[cfg(target_os = "windows")]
                    if let Some(stop) = &boot_paint_stop {
                        stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    self.error = Some(e);
                    event_loop.exit();
                    return;
                }
            }
            drop(boot_step);
            // The wgpu frames take the window over: stop the boot paint thread
            // before the first one presents.
            #[cfg(target_os = "windows")]
            if let Some(stop) = &boot_paint_stop {
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
            }

            self.window = Some(window);
        }
    }
    #[cfg(target_os = "ios")]
    fn update_boot_console(&self) {
        if self.options.as_ref().is_some_and(|options| options.offscreen) {
            return;
        }
        let Some(window) = self.window.as_deref() else {
            return;
        };
        let logs = horizon_client::logging::recent_lines();
        let first = logs.len().saturating_sub(10);
        let text = format!("Horizon Rust\n\n{}", logs[first..].join("\n"));
        window.set_boot_console(Some(&text));
    }
    #[cfg(target_os = "ios")]
    fn poll_boot_renderer(&mut self) {
        let result = self
            .boot_renderer
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match result {
            Some(Ok(Ok(renderer))) => {
                self.boot_renderer = None;
                self.renderer = Some(renderer);
            }
            Some(Ok(Err(error))) => {
                self.boot_renderer = None;
                log::error!("Horizon: iOS boot renderer failed: {error}");
                self.error = Some(std::io::Error::other(error).into());
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.boot_renderer = None;
                let error = std::io::Error::other(
                    "iOS boot renderer stopped before returning a result",
                );
                log::error!("Horizon: {error}");
                self.error = Some(error.into());
            }
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => {}
        }
    }
    pub(super) fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WindowId,
        mut event: WindowEvent,
    ) {
        if self.window.as_ref().is_none_or(|w| w.id() != id) {
            return;
        }
        if matches!(event, WindowEvent::Focused(false))
            && let Some(released) = self.touch_mouse.cancel(DeviceId::dummy())
        {
            self.window_event(event_loop, id, released);
        }
        // The preparation console has no invisible title buttons underneath it.
        if self.show_startup_console()
            && !matches!(
                &event,
                WindowEvent::Resized(_)
                    | WindowEvent::RedrawRequested
                    | WindowEvent::CloseRequested
                    | WindowEvent::Focused(_)
            )
        {
            return;
        }
        if matches!(&event, WindowEvent::Touch(_)) {
            for translated in self.touch_mouse.translate(event) {
                self.window_event(event_loop, id, translated);
            }
            return;
        }
        follow_keymap(&mut event);
        if let Err(error) = self.menu_event(event_loop, event) {
            self.error = Some(error);
            event_loop.exit();
        }
    }
    /// The menu bundle arrived: rebuild the loading screen with the real atlas
    /// and title panorama.
    pub(super) fn set_ui(&mut self, gui: UiResources, root: PathBuf) {
        log::info!(
            "Horizon: loading the title artwork after {} ms",
            self.started.elapsed().as_millis()
        );
        let additional = self
            .options
            .as_ref()
            .map_or_else(Vec::new, |options| pack_finders::data_packs(&options.mods));
        self.menu
            .set_root(root, &self.settings, additional.into(), &gui.splashes);
        self.gui = Some(gui);
        self.title_drawn = false;
        horizon_client::ui_theme::reset_atlas();
        self.apply_menu_settings();
        let Some(window) = self.window.clone() else {
            return;
        };
        let offscreen = self.options.as_ref().is_some_and(|o| o.offscreen);
        if let Some(renderer) = &mut self.renderer {
            renderer.release_surface();
        }
        let bundle = self.gui.as_ref().expect("the menu bundle was just set");
        let _step = startup::step("renderer.title_artwork");
        match loading_renderer(
            window,
            offscreen,
            Some(&bundle.atlas),
            Some(&bundle.panorama),
            self.renderer.as_ref(),
            self.settings.horizon.effective_api(),
            shader_packs::picked_pack_shape(&self.settings).ray_tracing,
            self.settings.horizon.ray_tracing,
        ) {
            Ok(r) => {
                self.renderer = Some(r);
                // The GPU holds the atlas now: keep its copy compressed until the world
                // renderer reads it at the handoff, as the game does after its first frame.
                if let Some(gui) = &mut self.gui {
                    gui.atlas.pack_pixels();
                }
            }
            Err(e) => self.error = Some(e),
        }
        // The title frame's wait starts once its renderer is built.
        self.ui_at = Some(Instant::now());
    }
    pub(super) fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // The loop may run once more after exit(): keep the first error, the
        // one that ended loading.
        if self.error.is_some() {
            event_loop.exit();
            return;
        }
        if horizon_threads::stop_requests() > 0 {
            // No world is open yet: nothing to save.
            event_loop.exit();
            return;
        }
        #[cfg(target_os = "ios")]
        {
            self.poll_boot_renderer();
            if self.error.is_some() {
                event_loop.exit();
                return;
            }
            if self.renderer.is_none() {
                self.update_boot_console();
                event_loop.set_control_flow(ControlFlow::WaitUntil(
                    Instant::now() + Duration::from_millis(16),
                ));
                return;
            }
        }
        if let Err(error) = self.poll_menu_resources() {
            self.error = Some(error);
            event_loop.exit();
            return;
        }
        self.poll_menu_realms(event_loop);
        if self.title_drawn
            && self
                .options
                .as_ref()
                .is_some_and(|o| o.benchmark.is_none() && !o.offscreen)
        {
            super::graphics_tuning::ready_at_title(&self.vanilla_root, &self.settings);
        }
        if let Some((redraw, next)) = super::graphics_tuning::title_redraw() {
            if redraw && let Some(w) = &self.window {
                w.request_redraw();
            }
            event_loop.set_control_flow(ControlFlow::WaitUntil(next));
            return;
        }
        if let Some(w) = &self.window {
            if self.options.as_ref().is_some_and(|o| o.offscreen) {
                self.draw();
            } else {
                w.request_redraw();
            }
        }
        event_loop.set_control_flow(ControlFlow::Poll);
    }
    pub(super) fn draw(&mut self) {
        follow_window_size(self.window.as_deref(), self.renderer.as_mut());
        let Some(size) = self
            .renderer
            .as_ref()
            .map(|r| [r.config.width, r.config.height])
        else {
            return;
        };
        let mut batch = HudBatch::new(size, self.settings.gui_scale_inputs());
        let console = self.show_startup_console();
        if console {
            let atlas = self.gui.as_ref().map_or(&self.boot, |gui| &gui.atlas);
            let logs = horizon_client::logging::recent_lines();
            horizon_client::ui_theme::draw_boot(atlas, &mut batch, &logs);
        } else {
            self.draw_menu(&mut batch);
        }
        self.menu.frame_drawn((batch.width, batch.height));
        let mut frame = loading_frame(&batch);
        frame.yaw = self.panorama_rotation.update(
            self.started.elapsed().as_secs_f32(),
            self.settings.file.double("panoramaScrollSpeed") as f32,
        );
        if let Some(renderer) = &mut self.renderer {
            match renderer.render(&frame) {
                Ok(true) => {
                    #[cfg(target_os = "ios")]
                    if let Some(window) = self.window.as_deref() {
                        window.set_boot_console(None);
                    }
                    if !console && self.gui.is_some() && self.menu.pending.is_none() {
                        self.title_drawn = true;
                    }
                }
                Ok(_) => {}
                Err(e) => log::warn!("Horizon: loading screen frame failed: {e}"),
            }
        }
        if !self.shown {
            self.shown = true;
            startup::mark("loading_screen.shown");
            log::info!(
                "Horizon: loading screen shown after {} ms",
                self.started.elapsed().as_millis()
            );
        }
    }
    pub(super) fn finish(
        &mut self,
        mut loaded: Loaded,
    ) -> Result<Option<Box<dyn GameApp<'static>>>> {
        let handoff_at = Instant::now();
        let mut options = self.options.take().ok_or("loading already finished")?;
        options.resources = loaded.root.clone();
        // StartupMenu owns world selection until it can hand it to Game.
        options.world = None;
        options.server = None;
        let gui = self.gui.take().ok_or("missing menu bundle")?;
        let window = self.window.clone().ok_or("window closed")?;
        // Keep the loader's device and swap in the real textures in one step. The loading
        // screen draws no frame after this: its atlas texture is freed before the world
        // renderer uploads its own, so a phone never holds both (#15608).
        let mut previous = self.renderer.take();
        if let Some(renderer) = &mut previous {
            renderer.release_surface();
            if let Some(atlas) = &renderer.hud.atlas_texture {
                atlas.destroy();
            }
        }
        let renderer_at = Instant::now();
        let renderer = startup::time("renderer.world", || {
            build_renderer(
                window.clone(),
                options.offscreen,
                &loaded.pack,
                &gui,
                previous.as_ref(),
                loaded.renderer_cpu,
                self.settings.horizon.effective_api(),
                self.settings.horizon.translucent_batching,
                self.settings.vsync,
                &self.settings.horizon,
                shader_packs::picked_pack_shape(&self.settings),
                previous
                    .as_ref()
                    .map(|r| r.display_reading())
                    .unwrap_or_default(),
                (
                    self.settings.file.int("textureFiltering"),
                    self.settings.file.int("maxAnisotropyBit"),
                ),
            )
        })?;
        log::info!(
            "Horizon: world renderer ready after {} ms",
            self.started.elapsed().as_millis()
        );
        let renderer_ms = renderer_at.elapsed().as_millis();
        // The worker prepared the sound registry. Only opening the output remains
        // on the main thread: no sounds directory scan or preparation can hold the UI.
        let audio = if !options.execution_role.is_client() {
            Audio::silent(&loaded.pack.source)
        } else {
            Audio::with_registry_device(
                &loaded.pack.source,
                loaded.sound_registry,
                &self.settings.sound_device,
            )
        };
        // The menu read its language from the prepared root alone (`set_root`) and
        // `load_resources` skips it on this path: read it again with the mods' layers, in the
        // language picked in the menu.
        horizon_client::lang::set(horizon_client::lang::Language::load(
            &[&loaded.pack.source],
            &horizon_client::lang::code(),
        ));
        let pack_error = loaded.pack_error.or_else(|| self.pack_error.take());
        // The game borrows its shared resources for the process's lifetime,
        // like the single copy an integrated server would share.
        let res: &'static Arc<Resources> = Box::leak(Box::new(loaded.resources));
        let game_at = Instant::now();
        let game_step = startup::step("handoff.start_game");
        let Some(mut game) = start_game(
            res,
            loaded.pack,
            gui,
            options,
            pack_error,
            audio,
            self.vanilla_root.clone(),
            self.started,
            loaded.rest_loader,
            Some(self.settings.clone()),
            loaded.game_cpu,
            std::mem::take(&mut loaded.client_applies),
            loaded.entity_models,
        )?
        else {
            return Ok(None);
        };
        drop(game_step);
        let game_ms = game_at.elapsed().as_millis();
        game.renderer = Some(renderer);
        game.resize_state = Some(game.resize_state_of(window.inner_size()));
        game.window = Some(window);
        game.world_renderer_ready = true;
        game.fullscreen = self.fullscreen;
        game.panorama_rotation = self.panorama_rotation;
        self.menu.handoff(&mut game);
        if game.title.is_some() && game.options.benchmark.is_none() && !game.options.offscreen {
            super::graphics_tuning::ready_at_title(&self.vanilla_root, &game.settings);
        }
        game.apply_settings();
        game.previous = Instant::now();
        // Minecraft.onGameLoadFinished: a start that made it this far is clean.
        game.settings.file.set(
            "startedCleanly",
            horizon_client::options_file::V::Bool(true),
        );
        game.settings.save(&Game::options_path());
        log::info!(
            "Horizon: startup handoff {} ms (renderer {} ms, start_game {} ms)",
            handoff_at.elapsed().as_millis(),
            renderer_ms,
            game_ms
        );
        Ok(Some(app_hook::app_for(game)))
    }
}

/// The application: the loading screen until the resources are ready, then
/// the game itself, on the same event loop and window.
pub(super) enum App {
    Loading(Box<Loading>),
    Ready(Box<dyn GameApp<'static>>),
}
impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        match self {
            App::Loading(loading) => loading.resumed(event_loop),
            App::Ready(game) => game.resumed(event_loop),
        }
    }
    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        match self {
            App::Loading(loading) => {
                if let Some(id) = loading.window.as_ref().map(|window| window.id()) {
                    loading.window_event(event_loop, id, WindowEvent::Focused(false));
                }
            }
            App::Ready(game) => game.suspended(event_loop),
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        match self {
            App::Loading(loading) => loading.window_event(event_loop, id, event),
            App::Ready(game) => game.window_event(event_loop, id, event),
        }
    }
    fn device_event(&mut self, event_loop: &ActiveEventLoop, id: DeviceId, event: DeviceEvent) {
        if let App::Ready(game) = self {
            game.device_event(event_loop, id, event);
        }
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        enum Step {
            Waiting,
            Ready(Box<dyn GameApp<'static>>),
            Done,
            Failed(Box<dyn std::error::Error>),
        }
        let step = match self {
            App::Ready(game) => {
                game.about_to_wait(event_loop);
                return;
            }
            App::Loading(loading) => {
                loading.about_to_wait(event_loop);
                if loading.error.is_some() {
                    event_loop.exit();
                    return;
                }
                match if loading.menu.reload_packs || !loading.ready_for_handoff() {
                    None
                } else {
                    loading.loaded.take()
                } {
                    None => Step::Waiting,
                    Some(Err(e)) => Step::Failed(e.into()),
                    Some(Ok(loaded)) => match loading.finish(loaded) {
                        Ok(Some(game)) => Step::Ready(game),
                        Ok(None) => Step::Done,
                        Err(e) => Step::Failed(e),
                    },
                }
            }
        };
        match step {
            Step::Waiting => {}
            Step::Ready(game) => *self = App::Ready(game),
            Step::Done => event_loop.exit(),
            Step::Failed(e) => {
                if let App::Loading(loading) = self {
                    loading.error = Some(e);
                }
                event_loop.exit();
            }
        }
    }
    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        if let App::Ready(game) = self {
            game.exiting(event_loop);
        }
    }
}

/// Run iOS callbacks on a larger stack without leaving UIKit's main thread.
/// The fixed main stack is about 1 MiB: constructing the renderer or handing
/// resources to the game can exhaust it before the first frame is drawn.
/// The extra stack is reserved on demand and released after each callback.
pub(super) struct BigStack<'a, A: ?Sized>(pub &'a mut A);

impl<A: ?Sized> BigStack<'_, A> {
    #[inline]
    fn run<R>(&mut self, f: impl FnOnce(&mut A) -> R) -> R {
        #[cfg(target_os = "ios")]
        {
            let app = &mut *self.0;
            stacker::maybe_grow(4 << 20, 64 << 20, move || f(app))
        }
        #[cfg(not(target_os = "ios"))]
        f(self.0)
    }
}

impl<A: ApplicationHandler + ?Sized> ApplicationHandler for BigStack<'_, A> {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: winit::event::StartCause) {
        self.run(|app| app.new_events(event_loop, cause));
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.run(|app| app.resumed(event_loop));
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: ()) {
        self.run(|app| app.user_event(event_loop, event));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.run(|app| app.window_event(event_loop, id, event));
    }

    fn device_event(&mut self, event_loop: &ActiveEventLoop, id: DeviceId, event: DeviceEvent) {
        self.run(|app| app.device_event(event_loop, id, event));
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.run(|app| app.about_to_wait(event_loop));
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        self.run(|app| app.suspended(event_loop));
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        self.run(|app| app.exiting(event_loop));
    }

    fn memory_warning(&mut self, event_loop: &ActiveEventLoop) {
        self.run(|app| app.memory_warning(event_loop));
    }
}

/// UIKit owns the full-screen size; a desktop size would extend past the display.
pub(super) fn window_size(
    attributes: winit::window::WindowAttributes,
    size: [f64; 2],
) -> winit::window::WindowAttributes {
    if cfg!(target_os = "ios") {
        attributes
    } else {
        attributes.with_inner_size(winit::dpi::LogicalSize::new(size[0], size[1]))
    }
}

/// UIKit can settle the render view's bounds after creating its surface without
/// a Resized event. Keep rendering, input and HUD layout in the same coordinates.
pub(super) fn follow_window_size(window: Option<&Window>, renderer: Option<&mut Renderer>) {
    #[cfg(target_os = "ios")]
    if let (Some(window), Some(renderer)) = (window, renderer) {
        let size = window.inner_size();
        if size.width > 0
            && size.height > 0
            && (size.width, size.height) != (renderer.config.width, renderer.config.height)
        {
            renderer.resize(size.width, size.height);
            window.request_redraw();
        }
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (window, renderer);
}

/// Every launch reads the prepared game files (`horizon-prepare`'s output, whose
/// manifest is `horizon-resources.json`): without them, say where they were
/// looked for and how to get them, before a window or a loader starts. `get` is
/// the page a hook sends the player to (`horizon_hooks::engine::get_the_game`).
pub(super) fn missing_resources(
    root: &std::path::Path,
    get: Option<horizon_hooks::GetTheGame>,
) -> Option<String> {
    let shown = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
    if !root.join("horizon-resources.json").is_file() {
        let launcher = get.map_or(String::new(), |get| {
            format!(
                "Horizon is started from its launcher: download it at {} (Download). It needs \
                 your own Minecraft: Java Edition; the launcher signs you in and prepares the \
                 game files.\nDevelopers: ",
                get.address
            )
        });
        return Some(format!(
            "Horizon's prepared game files are missing: no horizon-resources.json in {}\n\
             {launcher}horizon-prepare --prepare, or pass --resources <folder>",
            shown.display(),
        ));
    }
    damaged_prepared(root).map(|problem| {
        format!(
            "Horizon's prepared game files are damaged: {problem} in {}\n\
             Prepare them again with the launcher, or: horizon-prepare --prepare",
            shown.display()
        )
    })
}

/// Which top-level prepared file a killed preparation or an interrupted copy
/// left unusable. The loader parses these before it can start; naming one
/// beats serde's bare "expected value at line 1 column 1".
pub(super) fn damaged_prepared(root: &std::path::Path) -> Option<String> {
    let manifest = root.join("horizon-resources.json");
    let bytes = std::fs::read(&manifest).ok()?;
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Some("horizon-resources.json is empty".into());
    }
    if serde_json::from_slice::<serde_json::Value>(&bytes).is_err() {
        return Some("horizon-resources.json is not valid JSON".into());
    }
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let path = entry.path();
        if path.extension() != Some(std::ffi::OsStr::new("json")) {
            continue;
        }
        if std::fs::metadata(&path).is_ok_and(|meta| meta.len() == 0) {
            return Some(format!("{} is empty", entry.file_name().to_string_lossy()));
        }
    }
    None
}

/// `Minecraft.<init>`: `startedCleanly` left false means the previous start
/// died before `onGameLoadFinished`. Vanilla then leaves fullscreen
/// ("resetting fullscreen mode") so a start that died on the display mode can
/// come back; the resource packs are rolled back only when their load fails
/// (`rollbackResourcePacks`), not here. True when the last start was unclean.
pub(super) fn unclean_start_recovery(settings: &mut Settings) -> bool {
    // Vanilla's field defaults true: only an explicit `false` is an unclean
    // start; an options file that never had the key is not one.
    let unclean = matches!(
        settings.file.get("startedCleanly"),
        Some(horizon_client::options_file::V::Bool(false))
    );
    if unclean {
        settings.fullscreen = false;
        settings.file.fullscreen_resolution = None;
        settings.horizon.msaa4x = false;
    }
    unclean
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unclean_start_recovery_resets_msaa4x() {
        let mut settings = Settings::default();
        settings.horizon.msaa4x = true;
        // Clean start leaves msaa4x untouched.
        assert!(!unclean_start_recovery(&mut settings));
        assert!(settings.horizon.msaa4x);

        // Unclean start resets msaa4x to false.
        settings.file.set(
            "startedCleanly",
            horizon_client::options_file::V::Bool(false),
        );
        assert!(unclean_start_recovery(&mut settings));
        assert!(!settings.horizon.msaa4x);
    }
}
