//! A phone's menu touch uses the mouse's click, release and drag contracts.
use crate::game::{
    Game, Screen,
    event_loop::EventLoopCtl,
    input_trace::InputOrigin,
    native_entity_refs::tests::{run_fresh_cases, with_client_game},
};
use horizon_client::{held::Source, items::ItemStack, motion::PlayerMotion, widgets};
use horizon_core::geometry::Vec3;
use mod_api::{
    ClientHost, Flow, Hooks, ModEntry, MouseButtonPreEvent, ScreenMouseDraggedPreEvent,
};
use std::sync::{Arc, Mutex};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::{DeviceId, MouseButton, Touch, TouchPhase, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    window::Window,
};

const SIZE: [u32; 2] = [640, 480];

#[derive(Default)]
struct Trace {
    buttons: Vec<bool>,
    drags: Vec<String>,
}

struct Probe(Arc<Mutex<Trace>>);

#[mod_api::__subscriptions]
impl Hooks for Probe {
    fn mouse_button_pre(&self, _: &mut dyn ClientHost, event: &mut MouseButtonPreEvent) -> Flow {
        assert_eq!(event.button, 0, "a menu touch is a left click");
        self.0.lock().unwrap().buttons.push(event.pressed);
        Flow::Continue
    }

    fn screen_mouse_dragged_pre(
        &self,
        _: &dyn ClientHost,
        event: &mut ScreenMouseDraggedPreEvent<'_>,
    ) -> Flow {
        self.0.lock().unwrap().drags.push(event.screen.id.to_owned());
        Flow::Continue
    }
}

struct TestLoop;

impl EventLoopCtl for TestLoop {
    fn exit(&self) {
        panic!("a menu touch must not quit the game");
    }

    fn set_control_flow(&self, _: ControlFlow) {}
}

fn touch(game: &mut Game<'_>, finger: u64, phase: TouchPhase, at: (f32, f32)) {
    let id = game.window.as_ref().unwrap().id();
    let scale = game.gui_batch().unwrap().scale;
    game.handle_window_event(
        &TestLoop,
        id,
        WindowEvent::Touch(Touch {
            device_id: DeviceId::dummy(),
            phase,
            location: PhysicalPosition::new(f64::from(at.0 * scale), f64::from(at.1 * scale)),
            force: None,
            id: finger,
        }),
        InputOrigin::Agent,
    );
    assert!(game.error.is_none());
}

/// A title tap starts world loading before its finger lifts. Loading ignores new
/// taps, but must still cancel the title's held pointer for the next screen.
fn finish_title_touch_while_loading(game: &mut Game<'_>, finger: u64, phase: TouchPhase) {
    let title = game.title.take();
    let screen = game.screen;
    game.title = Some(game.new_title(game.save.root.clone()));
    game.screen = Screen::Playing;
    touch(game, finger, TouchPhase::Started, (1.0, 1.0));
    game.pending_entry = Some(crate::game::resource_loader::PendingWorldEntry::Local {
        folder: "touch-loading-fixture".into(),
        name: None,
        seed: None,
        creative: false,
        create: None,
        existing_only: true,
    });
    touch(game, finger, phase, (1.0, 1.0));
    // A different finger cannot press a new title control during loading.
    touch(game, finger + 1, TouchPhase::Started, (1.0, 1.0));
    touch(game, finger + 1, TouchPhase::Ended, (1.0, 1.0));
    game.pending_entry = None;
    assert!(
        game.physical_buttons.is_empty(),
        "a title touch released during loading must not leave the mouse held",
    );
    // A stale title click also keeps a gameplay touch attack held: its release
    // waits for the physical left button, which no finger is holding any more.
    game.title = None;
    game.screen = Screen::Playing;
    let toggle_attack = game.settings.toggle_attack;
    game.settings.toggle_attack = false;
    game.mouse_mapping(MouseButton::Left, true, Source::Pad).unwrap();
    assert!(game.left, "the gameplay touch starts an attack");
    game.mouse_mapping(MouseButton::Left, false, Source::Pad).unwrap();
    assert!(!game.left, "lifting the gameplay touch ends the attack");
    game.settings.toggle_attack = toggle_attack;
    game.title = title;
    game.screen = screen;
}

/// Use the rendered slot and slider rectangles, not a parallel hit-test implementation.
/// The raw hooks and drag hook must also receive the touches: updating only the screen's
/// inner click dispatcher loses both the raw hook and the held-button state for a drag.
#[test]
#[ignore = "daily"]
fn touches_pick_up_inventory_items_and_drag_settings_with_mouse_hooks() {
    if run_fresh_cases(
        "game::touch_input_tests::touches_pick_up_inventory_items_and_drag_settings_with_mouse_hooks",
        "HORIZON_TOUCH_MENU_FIXTURE",
        &["window"],
    ) {
        return;
    }
    let trace = Arc::new(Mutex::new(Trace::default()));
    let mods = vec![ModEntry::new("touch-menus", Box::new(Probe(trace.clone())))].into();
    mod_platform::testing::with_mods(mods, || {
        with_client_game(|game| {
            let mut builder = EventLoop::builder();
            #[cfg(target_os = "linux")]
            {
                use winit::platform::x11::EventLoopBuilderExtX11;
                builder.with_x11().with_any_thread(true);
            }
            #[cfg(target_os = "windows")]
            {
                use winit::platform::windows::EventLoopBuilderExtWindows;
                builder.with_any_thread(true);
            }
            let event_loop = builder.build().unwrap();
            #[allow(deprecated)]
            let window = Arc::new(
                event_loop
                    .create_window(
                        Window::default_attributes()
                            .with_visible(false)
                            .with_inner_size(PhysicalSize::new(SIZE[0], SIZE[1])),
                    )
                    .unwrap(),
            );
            game.options.offscreen = true;
            game.renderer = Some(game.new_renderer(window.clone()).unwrap());
            game.window = Some(window);
            game.pad.touch_loaded = true;
            game.title = None;
            game.player = Some(PlayerMotion::new(game.motion, Vec3::ZERO).unwrap());

            game.screen = Screen::Inventory;
            finish_title_touch_while_loading(game, 40, TouchPhase::Ended);
            assert_eq!(
                trace.lock().unwrap().buttons,
                [true, false],
                "loading releases the title tap and does not accept another press",
            );
            trace.lock().unwrap().buttons.clear();
            // The system can take a menu touch without ever sending its lift.
            // Returning to the app must let a new finger pick up an item.
            touch(game, 60, TouchPhase::Started, (1.0, 1.0));
            let id = game.window.as_ref().unwrap().id();
            for focused in [false, true] {
                game.handle_window_event(
                    &TestLoop,
                    id,
                    WindowEvent::Focused(focused),
                    InputOrigin::Agent,
                );
            }
            assert!(game.physical_buttons.is_empty());
            assert_eq!(trace.lock().unwrap().buttons, [true, false]);
            trace.lock().unwrap().buttons.clear();
            game.inventory[0] = Some(ItemStack::new("minecraft:stone", 12));
            let batch = game.hud(SIZE);
            let (ox, oy) = game.inventory_origin(&batch);
            let (sx, sy) = game.slot_position(0);
            let slot = (ox + sx + 8.0, oy + sy + 8.0);
            touch(game, 1, TouchPhase::Started, slot);
            touch(game, 1, TouchPhase::Ended, slot);
            assert!(game.inventory[0].is_none(), "the touched slot was picked up");
            let carried = game.carried.take().expect("the inventory stack is carried");
            assert_eq!((carried.item.as_str(), carried.count), ("minecraft:stone", 12));
            assert_eq!(trace.lock().unwrap().buttons, [true, false]);

            game.open_options(false);
            trace.lock().unwrap().buttons.clear();
            finish_title_touch_while_loading(game, 50, TouchPhase::Cancelled);
            assert_eq!(
                trace.lock().unwrap().buttons,
                [true, false],
                "a system-cancelled title tap also releases through loading",
            );
            let _ = widgets::take();
            let _ = game.hud(SIZE);
            widgets::end_frame(1);
            let slider = widgets::last_labelled()
                .into_iter()
                .find(|widget| widget.id == Some("fov"))
                .expect("the FOV slider is visible on settings");
            let widgets::Kind::Slider { track: [left, width], .. } = slider.kind else {
                panic!("the FOV control is a slider");
            };
            let start = (left + width * 0.25, slider.y + slider.h / 2.0);
            let end = (left + width * 0.75, start.1);
            trace.lock().unwrap().buttons.clear();
            touch(game, 2, TouchPhase::Started, start);
            let first = game.settings.fov;
            touch(game, 2, TouchPhase::Moved, end);
            assert!(game.settings.fov > first + 20.0, "the held touch drags the slider");
            touch(game, 2, TouchPhase::Ended, end);
            assert_eq!(trace.lock().unwrap().buttons, [true, false]);
            assert_eq!(trace.lock().unwrap().drags, ["options"]);

            // Lifting the finger ends the drag: a later stray move cannot change the value.
            let released = game.settings.fov;
            touch(game, 2, TouchPhase::Moved, start);
            assert_eq!(game.settings.fov, released);
        });
    });
}
