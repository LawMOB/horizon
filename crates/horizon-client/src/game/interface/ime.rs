//! Input method (IME) text: committed composition goes to the focused text
//! field through the same sinks the keyboard and `horizon-ctl type` use.
//! The window only asks the OS for an input method while such a field has
//! focus, so movement keys keep arriving as plain key events.
use super::{Game, Screen, books::BookScreen, editor_overlay::EditorOverlay};
use horizon_client::{
    hud::HudBatch,
    preedit::{self, PreeditEvent},
};
#[cfg(any(target_os = "ios", test))]
use horizon_client::widgets::{Kind, Target};

/// Dismissing UIKit's keyboard does not remove the game's logical text focus.
/// Keep that choice until a field is tapped again or its screen is left.
#[cfg(any(target_os = "ios", test))]
#[derive(Default)]
pub(super) struct IosKeyboard {
    dismissed_on: Option<u64>,
}

#[cfg(any(target_os = "ios", test))]
impl IosKeyboard {
    fn tap(&mut self, screen: u64, at: (f32, f32), targets: &[Target], requested: bool) {
        let field = targets.iter().any(|target| {
            let [x, y, w, h] = target.rect;
            target.kind == Kind::Field
                && at.0 >= x
                && at.0 < x + w
                && at.1 >= y
                && at.1 < y + h
        });
        if field {
            self.dismissed_on = None;
        } else if requested {
            self.dismissed_on = Some(screen);
        }
    }

    fn allow(&mut self, focused: bool, screen: u64) -> bool {
        if !focused || self.dismissed_on != Some(screen) {
            self.dismissed_on = None;
        }
        focused && self.dismissed_on.is_none()
    }
}

#[cfg(any(target_os = "ios", test))]
fn defer_ime_show(pending: &mut bool, candidate: bool) -> bool {
    let defer = candidate && !*pending;
    *pending = defer;
    defer
}

#[cfg(test)]
#[test]
fn transient_menu_focus_never_opens_the_keyboard() {
    let mut pending = false;
    // First field vanishes. The next menu keeps its field focused.
    assert!(defer_ime_show(&mut pending, true));
    assert!(!defer_ime_show(&mut pending, false));
    assert!(defer_ime_show(&mut pending, true));
    assert!(!defer_ime_show(&mut pending, true));
    assert!(!pending);
}

#[cfg(test)]
mod keyboard_dismissal_tests {
    use super::*;

    const FIELD: Target = Target {
        rect: [10.0, 20.0, 100.0, 20.0],
        kind: Kind::Field,
    };

    #[test]
    fn outside_tap_keeps_keyboard_hidden_until_a_field_is_tapped() {
        let mut keyboard = IosKeyboard::default();
        assert!(keyboard.allow(true, 7));
        keyboard.tap(7, (50.0, 80.0), &[FIELD], true);
        for _ in 0..3 {
            assert!(!keyboard.allow(true, 7));
        }
        keyboard.tap(7, (50.0, 80.0), &[FIELD], false);
        assert!(!keyboard.allow(true, 7));
        keyboard.tap(7, (50.0, 30.0), &[FIELD], false);
        assert!(keyboard.allow(true, 7));
    }

    #[test]
    fn leaving_the_field_or_screen_allows_the_next_keyboard() {
        let mut keyboard = IosKeyboard::default();
        keyboard.tap(7, (50.0, 80.0), &[FIELD], true);
        assert!(!keyboard.allow(false, 7));
        assert!(keyboard.allow(true, 7));
        keyboard.tap(7, (50.0, 80.0), &[FIELD], true);
        assert!(keyboard.allow(true, 8));
        assert!(keyboard.allow(true, 7));
    }

    #[test]
    fn only_taps_inside_a_text_field_keep_the_keyboard_open() {
        let button = Target {
            kind: Kind::Button,
            ..FIELD
        };
        for (at, targets, want) in [
            ((10.0, 20.0), vec![FIELD], true),
            ((109.0, 39.0), vec![FIELD], true),
            ((9.0, 30.0), vec![FIELD], false),
            ((110.0, 30.0), vec![FIELD], false),
            ((50.0, 19.0), vec![FIELD], false),
            ((50.0, 40.0), vec![FIELD], false),
            ((50.0, 30.0), vec![button], false),
            ((50.0, 30.0), vec![], false),
        ] {
            let mut keyboard = IosKeyboard::default();
            keyboard.tap(7, at, &targets, true);
            assert_eq!(keyboard.allow(true, 7), want, "tap at {at:?}");
        }
    }

    #[test]
    fn tapping_before_a_keyboard_is_requested_does_not_suppress_it() {
        let mut keyboard = IosKeyboard::default();
        keyboard.tap(7, (50.0, 80.0), &[], false);
        assert!(keyboard.allow(true, 7));
    }
}

impl Game<'_> {
    /// Whether a text box has focus right now (the fields `ime_commit` can fill).
    pub(super) fn text_field_focused(&mut self) -> bool {
        if self.dialog_open() {
            return self.dialog_has_text_field();
        }
        #[cfg(all(feature = "horizon-extras", target_os = "ios"))]
        match self.screen {
            Screen::Mod if self.mod_screen() == Some(mod_villager::MOD_ID) => {
                return self.pad_mod_field_focused() || mod_villager::editing_text(false);
            }
            Screen::Inventory if self.station.as_ref().is_some_and(|s| s.merchant.is_some())
                && mod_villager::editing_text(true) => return true,
            _ => {}
        }
        if self.title_input_active()
            && let Some(title) = self.title.as_mut()
        {
            // A caret field, an append-only one (`focused_field`), or a game
            // rule's box (`has_caret_field` asks the rules screen itself, and
            // `title_edit` types into it).
            return title.has_caret_field() || title.focused_field().is_some();
        }
        if let Some(editor) = self.active_editor_overlay() {
            return editor == EditorOverlay::Sign
                || matches!(self.book, Some(BookScreen::Edit { .. }));
        }
        match self.screen {
            Screen::Chat | Screen::CommandBlock | Screen::Social => true,
            // Native mod widgets report focus as they draw, just as they do for
            // the controller keyboard. Let UIKit and desktop IMEs type into them too.
            Screen::Mod => self.pad_mod_field_focused(),
            Screen::DebugOptions => self
                .debug_options
                .as_ref()
                .is_some_and(|s| s.search_focused()),
            // The language list's search, the settings search and the pack
            // screen's search (OptionsUi::typing).
            Screen::Options => self.ui.options.typing(),
            Screen::WorldOptions => self.world_options_typing(),
            Screen::Creative => self.mod_browser_typing() || self.creative_screen.tab().search,
            Screen::BlockEditor => self.block_editor.as_ref().is_some_and(|s| s.text_focused()),
            Screen::Inventory => {
                self.mod_browser_typing() || self.recipe_search_focused() || self.station_typing()
            }
            _ => false,
        }
    }

    /// Allow the input method only while a text box has focus.
    pub(super) fn sync_ime(&mut self) {
        if cfg!(target_os = "ios") && !self.focused {
            return;
        }
        horizon_client::screen_keyboard::watch();
        #[cfg(target_os = "ios")]
        let restore = std::mem::take(&mut self.ios_restore_ime);
        #[cfg(not(target_os = "ios"))]
        let restore = false;
        let want = self.text_field_focused();
        #[cfg(target_os = "ios")]
        let want = if self.pad.ios_keyboard.dismissed_on.is_some() {
            let screen = self.key_screen();
            self.pad.ios_keyboard.allow(want, screen)
        } else {
            want
        };
        #[cfg(target_os = "ios")]
        {
            // A menu can expose a focused field for a single draw. Filter
            // that transition only; chat, restoration and hides are immediate.
            let transient = want && !self.ime_allowed && !restore && self.screen != Screen::Chat;
            if defer_ime_show(&mut self.ios_pending_ime_show, transient) {
                return;
            }
        }
        if (restore || want != self.ime_allowed)
            && let Some(window) = &self.window
        {
            #[cfg(target_os = "ios")]
            let _keyboard = horizon_client::spans::guard(if restore && want == self.ime_allowed {
                "ios_keyboard_restore"
            } else if want {
                "ios_keyboard_show"
            } else {
                "ios_keyboard_hide"
            });
            window.set_ime_allowed(want);
            if want == self.ime_allowed {
                return;
            }
            self.ime_allowed = want;
            // The field lost the focus (or a new one took it): the composition
            // and the candidate window's place belong to the old one.
            self.ime_area = None;
            if !want {
                preedit::reset();
            }
        }
    }

    /// The first menu finger uses the fields and GUI coordinates drawn by the
    /// screen. Its mouse press still reaches the normal button/field handler.
    #[cfg(target_os = "ios")]
    pub(super) fn ios_keyboard_touch(&mut self, position: winit::dpi::PhysicalPosition<f64>) {
        let requested = self.ime_allowed || self.ios_pending_ime_show;
        if !requested && self.pad.ios_keyboard.dismissed_on.is_none() {
            return;
        }
        let Some(renderer) = &self.renderer else {
            return;
        };
        let size = [renderer.config.width, renderer.config.height];
        let batch = HudBatch::new(size, self.settings.gui_scale_inputs());
        let at = horizon_client::viewport::physical_to_gui([position.x, position.y], size);
        let at = (at[0] as f32 / batch.scale, at[1] as f32 / batch.scale);
        let targets = horizon_client::widgets::last_targets();
        let screen = self.key_screen();
        self.pad.ios_keyboard.tap(screen, at, &targets, requested);
    }

    /// `WindowEvent::Ime(Preedit)`: `KeyboardHandler.textEditing`. The text
    /// still being composed is shown under the focused field's caret.
    pub(super) fn ime_preedit(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        let taken = self.text_field_focused();
        let event = PreeditEvent::from_winit(text, cursor);
        // ScreenEvent.Preedit.Pre, then the screen's handler (the focused
        // field takes it), then Preedit.Post when no field did.
        let empty = PreeditEvent::default();
        let shown = event.as_ref().unwrap_or(&empty);
        if self.dispatch_preedit_pre_hook(shown) {
            return;
        }
        if taken {
            preedit::set_preedit(event);
        } else {
            preedit::set_preedit(None);
            self.dispatch_preedit_post_hook(shown);
        }
    }

    /// `native_screen_preedit_pre` for the open screen: whether it cancelled.
    /// An empty `event` is a composition that ended. Nothing fires with no
    /// mod listening or no screen open.
    fn dispatch_preedit_pre_hook(&self, event: &PreeditEvent) -> bool {
        let mut canceled = false;
        if mod_api::__private::listened(mod_api::HookId::ScreenPreeditPre)
            && let Some(view) = self.observed_screen_view()
        {
            self.native_screen_preedit_pre(
                &view,
                &event.full_text,
                event.caret_position,
                &event.blocks,
                event.focused_block,
                &mut canceled,
            );
        }
        canceled
    }

    /// `native_screen_preedit_post` for the open screen, as the Pre.
    fn dispatch_preedit_post_hook(&self, event: &PreeditEvent) {
        if mod_api::__private::listened(mod_api::HookId::ScreenPreeditPost)
            && let Some(view) = self.observed_screen_view()
        {
            self.native_screen_preedit_post(
                &view,
                &event.full_text,
                event.caret_position,
                &event.blocks,
                event.focused_block,
            );
        }
    }

    /// With the frame's GUI built: draw the composition over it and move the
    /// input method's candidate window to the caret
    /// (`TextInputManager.setTextInputArea`, in window pixels).
    pub(super) fn flush_ime(&mut self, hud: &mut HudBatch) {
        preedit::draw_overlay(hud, &self.gui.atlas);
        let Some([x0, y0, x1, y1]) = preedit::take_text_input_area() else {
            return;
        };
        if cfg!(target_os = "ios") {
            return;
        }
        let scale = hud.scale;
        let size = self.renderer.as_ref().map_or_else(
            || {
                self.window
                    .as_ref()
                    .map(|window| window.inner_size().into())
                    .unwrap_or([1, 1])
            },
            |renderer| [renderer.config.width, renderer.config.height],
        );
        let at = horizon_client::viewport::gui_to_physical(
            [f64::from(x0 * scale), f64::from(y0 * scale)],
            size,
        );
        let extent = horizon_client::viewport::gui_to_physical(
            [f64::from((x1 - x0) * scale), f64::from((y1 - y0) * scale)],
            size,
        );
        let x = at[0].round() as i32;
        let y = at[1].round() as i32;
        let width = (extent[0].round() as i32).max(1);
        let height = (extent[1].round() as i32).max(1);
        let area = [x, y, width, height];
        if self.ime_area == Some(area) {
            return;
        }
        if let Some(window) = &self.window
            && self.ime_allowed
        {
            window.set_ime_cursor_area(
                winit::dpi::PhysicalPosition::new(x, y),
                winit::dpi::PhysicalSize::new(width as u32, height as u32),
            );
            self.ime_area = Some(area);
        }
    }

    /// Text the input method committed (`WindowEvent::Ime(Commit)`).
    pub(super) fn ime_commit(&mut self, text: &str) {
        preedit::mark_committed();
        if text.is_empty() {
            return;
        }
        // Dialogs have their own fields; the other topmost prompts take no text.
        if self.prompt_open() && !self.dialog_open() {
            return;
        }
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        // ScreenEvent.CharacterTyped.Pre: the input method's committed text
        // reaches a text box by characters, as a key's own text does, so the
        // open screen hears of each of them first and a cancelled one never
        // reaches the box.
        self.screen_text_each(&text, |game, c| game.ime_type(c));
    }

    /// A committed character into the focused text box.
    fn ime_type(&mut self, text: &str) {
        if !self.text_field_focused() {
            return;
        }
        if self.dialog_type(text) {
            return;
        }
        if self.title_input_active() {
            self.title_edit(Some(text), false);
        } else if let Some(editor) = self.active_editor_overlay() {
            self.editor_input(editor, None, Some(text));
        } else {
            match self.screen {
                Screen::Chat => self.chat_type(text),
                Screen::CommandBlock => self.command_block_type(text),
                Screen::Social => self.social_type(text),
                Screen::DebugOptions => self.debug_options_type(text),
                Screen::Options => self.ui.options.type_text(&self.gui.atlas, text),
                Screen::WorldOptions => self.world_options_text(Some(text)),
                Screen::BlockEditor => self.block_editor_type(text),
                Screen::Inventory | Screen::Creative if self.mod_browser_typing() => {
                    self.mod_browser_text(Some(text), false)
                }
                Screen::Creative => self.creative_search_edit(Some(text)),
                Screen::Inventory if self.recipe_search_focused() => {
                    self.recipe_text(Some(text), false)
                }
                Screen::Inventory => self.station_text(Some(text), false),
                _ => {}
            }
        }
    }
}
