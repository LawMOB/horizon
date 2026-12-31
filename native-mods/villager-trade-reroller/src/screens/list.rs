//! `EnchantTargetListScreen`.

use mod_api::{ClientHost, DrawContext, Text};

use super::{rect, text, Action, Nav, Ui, View};
use crate::access::Access;
use crate::config::Kind;
use crate::controller::{self, State};
use crate::names::{self, Workstation, WORKSTATIONS};
use crate::{setup, Data, Effect, MOD_ID};

const TOP: f32 = 44.0;
const ROW: f32 = 46.0;

#[derive(Default)]
pub(crate) struct ListScreen {
    ui: Ui,
    /// The buttons inside the scrolling list, clipped with it.
    rows: Ui,
    scroll: f32,
    count: usize,
    height: f32,
    world: bool,
    dragging: bool,
}

impl ListScreen {
    fn list_height(&self) -> f32 {
        (self.ui.size[1] - 140.0).max(28.0)
    }
    fn max_scroll(&self) -> f32 {
        (self.count as f32 * ROW + 4.0 - self.list_height()).max(0.0)
    }
    fn row_top(&self, i: usize) -> f32 {
        TOP + 4.0 + i as f32 * ROW - self.scroll
    }
    fn lay_rows(&mut self) {
        let width = self.ui.size[0] as i32;
        let (x, w) = (18, width - 36);
        self.rows.begin();
        for i in 0..self.count {
            let y = self.row_top(i) as i32;
            if (y + 32) as f32 <= TOP || y as f32 >= TOP + self.list_height() {
                continue;
            }
            self.rows.key(rect(x + w - 122, y + 12, 56, 20), "button.edit", Action::Edit(i), true);
            self.rows.key(rect(x + w - 62, y + 12, 62, 20), "button.remove", Action::Remove(i), true);
        }
    }
    fn scroll_to(&mut self, value: f32) {
        self.scroll = value.clamp(0.0, self.max_scroll());
        self.lay_rows();
    }
    /// The scrollbar's column, right of the rows.
    fn bar_x(&self) -> f32 {
        self.ui.size[0] - 16.0 + 8.0
    }
    fn drag_bar(&mut self, y: f32) {
        let (height, content) = (self.list_height(), self.count as f32 * ROW + 4.0);
        let thumb = (height * height / content).floor().max(32.0).min(height - 8.0);
        let at = (y - TOP - thumb / 2.0) / (height - thumb).max(1.0);
        self.scroll_to(at * self.max_scroll());
    }
}

impl View for ListScreen {
    fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }
    fn saves_on_close(&self) -> bool {
        true
    }
    fn prepare(&mut self, data: &mut Data, game: &mut dyn Access) {
        controller::pause_for_config(data, game);
        self.world = game.vr_player().is_some();
    }

    fn layout(&mut self, host: &dyn ClientHost, data: &Data, size: [f32; 2]) {
        self.ui.size = size;
        let (width, height) = (size[0] as i32, size[1] as i32);
        let station = Workstation::from(&data.config.workstation);
        self.count = data.config.targets.len();
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        self.ui.begin();
        let gap = 4;
        let w = (width - 24 - gap * 2) / 3;
        let (second, third) = (12 + w, 16 + 2 * w);
        self.ui.key(rect(8, height - 68, w, 20), "button.add_enchantment", Action::AddBook, station.id == "lectern");
        self.ui.key(rect(8, height - 92, w, 20), "wishlists.title", Action::Wishlists, true);
        let any = data.config.targets.iter().any(|t| t.best_price >= 0);
        self.ui.key(rect(second, height - 92, w, 20), "results.title", Action::Results, any);
        self.ui.key(rect(third, height - 92, w, 20), "setup.title", Action::Setup, self.world);
        self.ui.key(rect(second, height - 68, w, 20), "button.add_item", Action::AddItem, true);
        self.ui.key(rect(third, height - 68, w, 20), "button.more_settings_short", Action::MoreSettings, true);
        self.ui.key(rect(8, height - 44, w, 20), "session.resume", Action::Resume, self.world);
        self.ui.key(rect(second, height - 44, w, 20), "session.new", Action::NewSession, self.world);
        self.ui.key(rect(third, height - 44, w, 20), "button.done", Action::Done, true);
        self.ui.key(rect(width - 100, 20, 92, 20), "hud.move", Action::MoveHud, true);
        let label = Text::translate("villager-reroll.workstation", vec![Text::literal(station.name(host))]);
        self.ui.button(rect(8, 20, width - 112, 20), label, Action::Station, true);
        self.ui.end(host);
        self.height = size[1];
        self.lay_rows();
    }

    fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, data: &mut Data, mouse: [f32; 2]) {
        super::background(host, draw);
        let [width, height] = draw.size();
        let list_h = self.list_height();
        draw.tiled_sprite("gui/inworld_menu_list_background", [0.0, TOP, width, list_h], 32.0, u32::MAX);
        let mut x = 0.0;
        while x < width {
            draw.sprite("gui/inworld_header_separator", [0.0, 0.0, 32.0, 2.0], [x, TOP - 2.0, 32.0, 2.0], None);
            draw.sprite("gui/inworld_footer_separator", [0.0, 0.0, 32.0, 2.0], [x, TOP + list_h, 32.0, 2.0], None);
            x += 32.0;
        }
        let clipped = draw.push_clip([0.0, TOP, width, list_h]).is_ok();
        let (x, w) = (18, width as i32 - 36);
        for (i, target) in data.config.targets.iter().enumerate() {
            let y = self.row_top(i) as i32;
            if (y + 32) as f32 <= TOP || y as f32 >= TOP + list_h {
                continue;
            }
            let id = if target.target_id().trim().is_empty() {
                names::tr(host, "hud.not_set_short", &[])
            } else {
                names::target(host, target)
            };
            text(draw, &id, x, y + 3, (w - 130).max(20), 0xFFFF_FFFF);
            let mut status = names::tr(host, &format!("search.status.{}", target.status.name().to_lowercase()), &[]);
            if target.best_price >= 0 {
                let best = [target.best_price.to_string(), target.best_quantity.to_string()];
                status.push_str(" | ");
                status.push_str(&names::tr(host, "search.best", &[&best[0], &best[1]]));
            }
            text(draw, &status, x, y + 17, (w - 130).max(20), 0xFFFF_CC66);
        }
        let inside = mouse[1] >= TOP && mouse[1] < TOP + list_h;
        let row_mouse = if inside { mouse } else { [-1.0, -1.0] };
        if let Err(e) = self.rows.widgets.draw(draw, host, row_mouse) {
            eprintln!("[Reroller] list buttons not drawn: {e:?}");
        }
        if clipped {
            let _ = draw.pop_clip();
        }
        if self.max_scroll() > 0.0 {
            let content = self.count as f32 * ROW + 4.0;
            let thumb = (list_h * list_h / content).floor().max(32.0).min(list_h - 8.0);
            let top = TOP + (self.scroll * (list_h - thumb) / self.max_scroll()).floor();
            let bar = self.bar_x();
            draw.gui_nine_slice("widget/scroller_background", [bar, TOP, 6.0, list_h], u32::MAX);
            draw.gui_nine_slice("widget/scroller", [bar, top, 6.0, thumb], u32::MAX);
        }
        if let Err(e) = self.ui.widgets.draw(draw, host, mouse) {
            eprintln!("[Reroller] buttons not drawn: {e:?}");
        }
        draw.text(&names::tr(host, "screen.title", &[]), [8.0, 6.0], 0xFFFF_AA00, true);
        let stats = if data.controller.state == State::Paused {
            data.controller.status(host)
        } else {
            let attempts = data.controller.stats.attempts.to_string();
            let seconds = data.controller.stats.seconds().to_string();
            names::tr(host, "session.stats", &[&attempts, &seconds])
        };
        text(draw, &stats, 8, height as i32 - 16, width as i32 - 16, 0xFFAA_AAAA);
        // The resume button's tooltip is the controller's status.
        let w = (width as i32 - 32) / 3;
        if mouse[0] >= 8.0
            && mouse[0] < (8 + w) as f32
            && mouse[1] >= height - 44.0
            && mouse[1] < height - 24.0
            && let Err(e) = draw.gui_tooltip(&[Text::literal(data.controller.status(host))], mouse)
        {
            eprintln!("[Reroller] tooltip not drawn: {e:?}");
        }
    }

    fn pressed(&mut self, action: Action, data: &mut Data, game: &mut dyn Access) -> Nav {
        match action {
            Action::AddBook => Nav::Push(Box::new(super::picker::PickerScreen::new(Kind::Enchantment))),
            Action::AddItem => Nav::Push(Box::new(super::picker::PickerScreen::new(Kind::Item))),
            Action::Wishlists => Nav::Push(Box::new(super::wishlists::WishlistsScreen::default())),
            Action::Results => Nav::Push(Box::new(super::found::FoundScreen::default())),
            Action::Setup => {
                crate::take_opened_from_mods_page(); // `setScreen(null)`
                game.host_mut().mod_screen_close(MOD_ID);
                setup::from_crosshair(data, game);
                Nav::Clear
            }
            Action::Resume => {
                crate::take_opened_from_mods_page();
                game.host_mut().mod_screen_close(MOD_ID);
                controller::resume(data, game);
                Nav::Clear
            }
            Action::NewSession => {
                crate::take_opened_from_mods_page();
                game.host_mut().mod_screen_close(MOD_ID);
                controller::new_session(data, game);
                Nav::Clear
            }
            Action::Done => {
                data.effects.push(Effect::Save);
                Nav::Pop
            }
            Action::MoreSettings => Nav::Push(Box::<super::more::MoreScreen>::default()),
            Action::MoveHud => Nav::Push(Box::new(super::hud_position::HudPositionScreen::default())),
            Action::Edit(i) if i < data.config.targets.len() => {
                Nav::Push(Box::new(super::target_edit::TargetEditScreen::new(i)))
            }
            Action::Remove(i) if i < data.config.targets.len() => {
                data.config.targets.remove(i);
                data.effects.push(Effect::Save);
                self.ui.dirty = true;
                Nav::Stay
            }
            Action::Station => {
                let station = Workstation::from(&data.config.workstation);
                let next = &WORKSTATIONS[(station.index() + 1) % WORKSTATIONS.len()];
                data.config.workstation = next.id.into();
                data.config.clear_lectern();
                data.setup.clear(&mut data.controller);
                data.effects.push(Effect::Save);
                self.ui.dirty = true;
                Nav::Stay
            }
            _ => Nav::Stay,
        }
    }

    fn click(&mut self, host: &dyn ClientHost, _data: &mut Data, at: [f32; 2], button: i32) -> bool {
        if at[1] < TOP || at[1] >= TOP + self.list_height() {
            return false;
        }
        if button == 0 && self.max_scroll() > 0.0 && at[0] >= self.bar_x() && at[0] < self.bar_x() + 6.0 {
            self.dragging = true;
            self.drag_bar(at[1]);
            return true;
        }
        let outcome = self.rows.widgets.mouse_pressed(host, at, button, 0);
        let taken = outcome != mod_api::client::widgets::Outcome::Ignored;
        self.rows.take(outcome);
        self.ui.pending.append(&mut self.rows.pending);
        taken
    }
    fn drag(&mut self, _data: &mut Data, at: [f32; 2], _button: i32) -> bool {
        if self.dragging {
            self.drag_bar(at[1]);
        }
        self.dragging
    }
    fn release(&mut self, button: i32) {
        self.dragging = false;
        self.rows.widgets.mouse_released(button);
    }
    fn scroll(&mut self, by: f32) {
        self.scroll_to(self.scroll - by * ROW / 2.0);
    }
}
