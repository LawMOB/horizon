//! `config/RerollerConfigScreen.java`: the "More Settings" YACL screen (also Mod Menu's Config button).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mod_api::{ClientHost, DrawContext, Text};
use yacl::api::{ButtonOption, ConfigCategory, OptionDescription, YaclOption, YetAnotherConfigLib};
use yacl::controllers::{IntegerSliderController, NumberFieldController, TickBoxController};
use yacl::gfx::MouseEvent;
use yacl::gui::{ScreenOverrides, YaclScreen};

use super::{Action, Nav, Ui, View};
use crate::access::{Access, Crosshair};
use crate::config::Config;
use crate::Data;

#[derive(Clone, Copy)]
enum Request {
    UsePosition,
    ClearPosition,
    MoveHud,
}

struct Defaults;
impl ScreenOverrides for Defaults {}

#[derive(Default)]
struct Shared {
    config: RefCell<Config>,
    saved: Cell<bool>,
    request: Cell<std::option::Option<Request>>,
}

/// The screen is made on the first tick, when the config is at hand.
#[derive(Default)]
pub(crate) struct MoreScreen {
    ui: Ui,
    open: std::option::Option<(YaclScreen, Rc<Shared>)>,
    key: String,
}

fn tr(key: &str) -> Text {
    Text::translate(format!("villager-reroll.{key}"), vec![])
}

fn about(key: &str) -> OptionDescription {
    OptionDescription::of([tr(key)])
}

fn button(shared: &Rc<Shared>, name: &str, about: OptionDescription, text: Text, request: Request) -> Rc<ButtonOption> {
    let shared = shared.clone();
    ButtonOption::create_builder()
        .name(tr(name))
        .description(about)
        .text(text)
        .action(move |_, _| shared.request.set(Some(request)))
        .build()
}

macro_rules! bound {
    ($shared:ident, $key:expr, $about:expr, $field:ident, $default:expr) => {{
        let (get, set) = ($shared.clone(), $shared.clone());
        YaclOption::create_builder().name(tr($key)).description(about($about)).binding(
            $default,
            move || get.config.borrow().$field,
            move |v| set.config.borrow_mut().$field = v,
        )
    }};
}

/// The lectern fields show `shown` while no position is set, and write only what was typed.
fn coordinate(shared: &Rc<Shared>, key: &str, shown: i32, field: fn(&mut Config) -> &mut i32) -> Rc<YaclOption<i32>> {
    let (get, set) = (shared.clone(), shared.clone());
    YaclOption::create_builder()
        .name(tr(key))
        .description(about(&format!("{key}.desc")))
        .binding(
            shown,
            move || {
                let v = *field(&mut get.config.borrow_mut());
                if v == i32::MIN { shown } else { v }
            },
            move |v| *field(&mut set.config.borrow_mut()) = v,
        )
        .controller(NumberFieldController::<i32>::create())
        .build()
}

fn create(shared: &Rc<Shared>, position_key: &str) -> YetAnotherConfigLib {
    let pos = shared.config.borrow().lectern();
    let current = match pos {
        Some([x, y, z]) => Text::translate("villager-reroll.button.clear_position.current", vec![Text::literal(format!("{x}, {y}, {z}"))]),
        None => tr("button.clear_position.not_set"),
    };
    let use_about = OptionDescription::of([Text::translate(
        "villager-reroll.button.use_my_position.desc",
        vec![Text::literal(position_key)],
    )]);
    let lectern = ConfigCategory::create_builder()
        .name(tr("category.lectern_setup"))
        .tooltip([tr("category.lectern_setup.tooltip")])
        .option(button(shared, "button.use_my_position", use_about, tr("button.use_my_position.set.no_pos"), Request::UsePosition).any())
        .option(button(shared, "button.clear_position", about("button.clear_position.desc"), current, Request::ClearPosition).any())
        .option(coordinate(shared, "option.lectern_x", 0, |c| &mut c.lectern_x).any())
        .option(coordinate(shared, "option.lectern_y", 64, |c| &mut c.lectern_y).any())
        .option(coordinate(shared, "option.lectern_z", 0, |c| &mut c.lectern_z).any())
        .build();
    let timing = ConfigCategory::create_builder()
        .name(tr("category.timing"))
        .tooltip([tr("category.timing.tooltip")])
        .option(
            bound!(shared, "option.close_delay", "option.close_delay.desc", close_delay_ticks, 20)
                .controller(IntegerSliderController::create(5, 100, 5))
                .build()
                .any(),
        )
        .option(
            bound!(shared, "option.retry_delay", "option.retry_delay.desc", retry_delay_ticks, 40)
                .controller(IntegerSliderController::create(10, 200, 10))
                .build()
                .any(),
        )
        .build();
    let tick = |o: yacl::api::OptionBuilder<bool>| o.controller(TickBoxController::create()).build().any();
    let display = ConfigCategory::create_builder()
        .name(tr("category.display"))
        .tooltip([tr("category.display.tooltip")])
        .option(tick(bound!(shared, "option.hud_overlay", "option.hud_overlay.desc", hud_enabled, true)))
        .option(tick(bound!(shared, "hud.details", "hud.details.desc", hud_details, false)))
        .option(tick(bound!(shared, "notification.sound", "notification.sound.desc", found_sound_enabled, true)))
        .option(tick(bound!(shared, "notification.toast", "notification.toast.desc", found_toast_enabled, true)))
        // Java gives this button no description.
        .option(button(shared, "hud.move", OptionDescription::default(), tr("hud.move"), Request::MoveHud).any())
        .build();
    let saved = shared.clone();
    YetAnotherConfigLib::create_builder()
        .title(tr("screen.title"))
        .save(move || saved.saved.set(true))
        .category(lectern)
        .category(timing)
        .category(display)
        .build()
}

impl MoreScreen {
    fn build(&mut self, config: &Config) {
        let shared = Rc::new(Shared::default());
        *shared.config.borrow_mut() = config.clone();
        let screen = YaclScreen::new(create(&shared, &self.key), Rc::new(Defaults));
        self.open = Some((screen, shared));
    }

    pub fn draw(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
        let in_world = host.local_player().is_some();
        if let Some((screen, _)) = &mut self.open {
            let ticks = draw.game_time_delta_ticks();
            screen.render(host, draw, mouse, ticks, in_world);
        }
    }

    pub fn input(&mut self, f: impl FnOnce(&mut YaclScreen)) {
        if let Some((screen, _)) = &mut self.open {
            f(screen);
        }
    }

    pub fn editing_text(&self) -> bool {
        self.open.as_ref().is_some_and(|(screen, _)| screen.editing_text())
    }

    pub fn closed(&self) -> bool {
        self.open.as_ref().is_some_and(|(screen, _)| screen.is_closed())
    }

    /// The saves and button presses since the last tick.
    fn update(&mut self, data: &mut Data, game: &mut dyn Access) -> Nav {
        self.key = data.key_name(game.host(), "set_position");
        if self.open.is_none() {
            self.build(&data.config);
        }
        let Some((screen, shared)) = &mut self.open else { return Nav::Stay };
        screen.tick(game.host());
        if shared.saved.take() {
            let from = shared.config.borrow();
            let to = &mut data.config;
            (to.lectern_x, to.lectern_y, to.lectern_z) = (from.lectern_x, from.lectern_y, from.lectern_z);
            (to.close_delay_ticks, to.retry_delay_ticks) = (from.close_delay_ticks, from.retry_delay_ticks);
            (to.hud_enabled, to.hud_details) = (from.hud_enabled, from.hud_details);
            (to.found_sound_enabled, to.found_toast_enabled) = (from.found_sound_enabled, from.found_toast_enabled);
            data.effects.push(crate::Effect::Save);
        }
        if screen.is_closed() {
            return Nav::Pop;
        }
        match shared.request.take() {
            Some(Request::UsePosition) if game.vr_player().is_none() => {}
            Some(Request::UsePosition) => match game.vr_crosshair() {
                Crosshair::Block(pos) | Crosshair::Miss(pos) => {
                    data.config.set_lectern(pos);
                    data.effects.push(crate::Effect::Save);
                    self.build(&data.config);
                }
                _ => data.effects.push(crate::Effect::Chat(tr("chat.aim_first"))),
            },
            Some(Request::ClearPosition) => {
                data.config.clear_lectern();
                data.effects.push(crate::Effect::Save);
                self.build(&data.config);
            }
            Some(Request::MoveHud) => return Nav::Push(Box::new(super::hud_position::HudPositionScreen::default())),
            None => {}
        }
        Nav::Stay
    }
}

pub(crate) fn mouse(at: [f32; 2], button: i32, modifiers: u32) -> MouseEvent {
    MouseEvent { x: at[0] as f64, y: at[1] as f64, button: button.max(0) as u32, modifiers }
}

impl View for MoreScreen {
    fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }
    fn yacl(&mut self) -> std::option::Option<&mut MoreScreen> {
        Some(self)
    }
    fn layout(&mut self, _host: &dyn ClientHost, _data: &Data, _size: [f32; 2]) {}
    fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, _data: &mut Data, mouse: [f32; 2]) {
        self.draw(host, draw, mouse);
    }
    fn pressed(&mut self, _action: Action, _data: &mut Data, _game: &mut dyn Access) -> Nav {
        Nav::Stay
    }
    fn tick(&mut self, data: &mut Data, game: &mut dyn Access) -> Nav {
        self.update(data, game)
    }
}
