//! `dev.isxander.yacl3.gui`: the screen, its tab bar, option list and description panel.

mod button;
mod description;
mod nav_bar;
mod option_list;
mod screen;

pub use button::*;
pub use description::*;
pub use nav_bar::*;
pub use option_list::*;
pub use screen::*;

use mod_api::Text;

use crate::gfx::{Dim, Gfx};

/// What a mod changes in the screen, as Better Clouds' `ConfigScreen` and its mixins do. The
/// defaults are YACL's own.
#[allow(unused_variables)]
pub trait ScreenOverrides {
    /// Where the area under the tabs starts.
    fn tab_area_top(&self) -> i32 {
        23
    }
    /// True when it drew a control's box itself.
    fn draw_button_rect(&self, g: &mut Gfx, dim: Dim, hovered: bool, enabled: bool) -> bool {
        false
    }
    /// True when it drew the screen's background itself, the right pane's included.
    fn draw_background(&self, g: &mut Gfx) -> bool {
        false
    }
    fn before_nav_bar(&self, g: &mut Gfx) {}
    /// Before a label option is drawn over `dim`.
    fn before_label(&self, g: &mut Gfx, dim: Dim) {}
    /// Before a group's heading is drawn over `dim`.
    fn before_group(&self, g: &mut Gfx, dim: Dim) {}
    /// Added above and below a group's heading.
    fn group_padding(&self) -> i32 {
        0
    }
    /// Empty space after the last option.
    fn end_padding(&self) -> i32 {
        0
    }
    /// The main button closes the screen, and closing saves; Escape never warns.
    fn closing_saves(&self) -> bool {
        false
    }
    /// The Hide and Show labels of the button that then stands where Undo was.
    fn hide_show(&self) -> Option<(Text, Text)> {
        None
    }
    /// The tooltips of the Reset button with Shift held and not held: it then works only with
    /// Shift.
    fn reset_with_shift(&self) -> Option<(Text, Text)> {
        None
    }
}

/// YACL's own look.
pub struct NoOverrides;

impl ScreenOverrides for NoOverrides {}
