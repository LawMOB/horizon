//! What `GuiGraphicsExtractor`, `Font`, `Dimension` and `GuiUtils` give the Java widgets, over
//! Horizon's `DrawContext` and `ClientHost`.

use std::cell::{Cell, RefCell};

use mod_api::client::hud_layout::{Blend, GuiDraw, PoseOp};
use mod_api::text::TextStyle;
use mod_api::{ClientHost, DrawContext, Identifier, SoundPlay, Text};

/// `Font.lineHeight`.
pub const LINE_HEIGHT: i32 = 9;
pub const NAMESPACE: &str = "villager_yacl";

/// `Dimension<Integer>` / `MutableDimension<Integer>`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dim {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Dim {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Dim { x, y, width, height }
    }
    pub fn x_limit(&self) -> i32 {
        self.x + self.width
    }
    pub fn y_limit(&self) -> i32 {
        self.y + self.height
    }
    pub fn center_x(&self) -> i32 {
        self.x + self.width / 2
    }
    pub fn center_y(&self) -> i32 {
        self.y + self.height / 2
    }
    /// Both limits are inside, as in `DimensionIntegerImpl`.
    pub fn is_point_inside(&self, x: i32, y: i32) -> bool {
        x >= self.x && x <= self.x_limit() && y >= self.y && y <= self.y_limit()
    }
    pub fn with_x(self, x: i32) -> Self {
        Dim { x, ..self }
    }
    pub fn with_y(self, y: i32) -> Self {
        Dim { y, ..self }
    }
    pub fn with_width(self, width: i32) -> Self {
        Dim { width, ..self }
    }
    pub fn with_height(self, height: i32) -> Self {
        Dim { height, ..self }
    }
    pub fn moved(self, x: i32, y: i32) -> Self {
        Dim { x: self.x + x, y: self.y + y, ..self }
    }
    pub fn expanded(self, width: i32, height: i32) -> Self {
        Dim { width: self.width + width, height: self.height + height, ..self }
    }
    /// `ScreenRectangle.containsPoint` / `AbstractWidget.isMouseOver`: the far edges are outside.
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x as f64 && x < self.x_limit() as f64 && y >= self.y as f64 && y < self.y_limit() as f64
    }
    pub fn rect(&self) -> [f32; 4] {
        [self.x as f32, self.y as f32, self.width as f32, self.height as f32]
    }
}

pub const MOUSE_LEFT: u32 = 0;
pub const MOUSE_RIGHT: u32 = 1;
pub const MOUSE_MIDDLE: u32 = 2;

/// `MouseButtonEvent`.
#[derive(Clone, Copy, Debug)]
pub struct MouseEvent {
    pub x: f64,
    pub y: f64,
    pub button: u32,
    pub modifiers: u32,
}

/// `KeyEvent`; `key` is vanilla's name (`key.keyboard.left`).
#[derive(Clone, Copy, Debug)]
pub struct KeyEvent<'a> {
    pub key: &'a str,
    pub modifiers: u32,
}

const SHIFT: u32 = 1;
const CONTROL: u32 = 2;
const SUPER: u32 = 8;

/// `hasControlDown()`: Command on macOS, as in vanilla's `InputWithModifiers`.
fn control(modifiers: u32) -> bool {
    if cfg!(target_os = "macos") { modifiers & SUPER != 0 } else { modifiers & CONTROL != 0 }
}

impl MouseEvent {
    pub fn has_shift_down(&self) -> bool {
        self.modifiers & SHIFT != 0
    }
    pub fn has_control_down(&self) -> bool {
        control(self.modifiers)
    }
}

impl KeyEvent<'_> {
    pub fn name(&self) -> &str {
        self.key.strip_prefix("key.keyboard.").unwrap_or(self.key)
    }
    pub fn has_shift_down(&self) -> bool {
        self.modifiers & SHIFT != 0
    }
    pub fn has_control_down(&self) -> bool {
        control(self.modifiers)
    }
    fn shortcut(&self, key: &str) -> bool {
        self.name() == key && self.has_control_down() && !self.has_shift_down() && self.modifiers & 4 == 0
    }
    pub fn is_paste(&self) -> bool {
        self.shortcut("v")
    }
    pub fn is_copy(&self) -> bool {
        self.shortcut("c")
    }
    pub fn is_cut(&self) -> bool {
        self.shortcut("x")
    }
    pub fn is_select_all(&self) -> bool {
        self.shortcut("a")
    }
    /// Enter, keypad Enter or Space.
    pub fn is_selection(&self) -> bool {
        matches!(self.name(), "enter" | "keypad.enter" | "space")
    }
}

/// What a widget asks of the screen that holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenRequest {
    Close,
    FinishOrSave,
    CancelOrReset,
    Undo,
    /// `setScreen(screen)` with the screen itself: its widgets are made anew.
    Rebuild,
}

/// `YACLScreen.width`, `height` and `tabArea`, for the widgets that place themselves by it.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScreenInfo {
    pub width: i32,
    pub height: i32,
    pub tab_area: Dim,
}

/// Everything outside drawing: `Minecraft.getInstance()`, the font and the screen.
pub struct Cx<'a> {
    pub host: &'a dyn ClientHost,
    pub screen: ScreenInfo,
    pub in_world: bool,
    pub overrides: &'a dyn crate::gui::ScreenOverrides,
    pub requests: &'a RefCell<Vec<ScreenRequest>>,
}

impl Cx<'_> {
    pub fn request(&self, r: ScreenRequest) {
        self.requests.borrow_mut().push(r);
    }
    /// `Font.width(Component)`.
    pub fn width(&self, text: &Text) -> i32 {
        self.host.text_width(text).unwrap_or(0)
    }
    /// `Font.width(String)`.
    pub fn str_width(&self, text: &str) -> i32 {
        if text.is_empty() { 0 } else { self.width(&Text::literal(text)) }
    }
    /// `Component.getString()`.
    pub fn string(&self, text: &Text) -> String {
        self.host.text_string(text).unwrap_or_default()
    }
    /// `Font.split`.
    pub fn split(&self, text: &Text, width: i32) -> Vec<Text> {
        if self.string(text).is_empty() {
            return Vec::new();
        }
        self.host.text_split(text, width).unwrap_or_default()
    }
    /// `GuiUtils.shortenString`.
    pub fn shorten(&self, string: &str, max_width: i32, suffix: &str) -> String {
        let mut s: Vec<char> = string.chars().collect();
        if s.is_empty() {
            return String::new();
        }
        let suffix: Vec<char> = suffix.chars().collect();
        let mut first = true;
        while self.str_width(&s.iter().collect::<String>()) > max_width {
            let cut = 1 + if first { 1 } else { suffix.len() + 1 };
            s.truncate(s.len().saturating_sub(cut));
            s = s.iter().collect::<String>().trim().chars().collect();
            s.extend(&suffix);
            if s == suffix {
                break;
            }
            first = false;
        }
        s.into_iter().collect()
    }
    /// `Component.literal(shortenString(text.getString(), ...)).setStyle(text.getStyle())`.
    pub fn shorten_text(&self, text: &Text, max_width: i32) -> Text {
        if self.width(text) <= max_width {
            // Same characters and style; keep the component so nested styles still show.
            return text.clone();
        }
        Text::literal(self.shorten(&self.string(text), max_width, "...")).with_style(text.style.clone())
    }
    /// `AbstractWidget.playDownSound`.
    pub fn play_down_sound(&self) {
        self.host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
    }
    pub fn has_shift_down(&self) -> bool {
        self.host.is_key_down("key.keyboard.left.shift") || self.host.is_key_down("key.keyboard.right.shift")
    }
    pub fn has_control_down(&self) -> bool {
        let (l, r) = if cfg!(target_os = "macos") { ("left.win", "right.win") } else { ("left.control", "right.control") };
        self.host.is_key_down(&format!("key.keyboard.{l}")) || self.host.is_key_down(&format!("key.keyboard.{r}"))
    }
    /// `GuiUtils.translatableFallback`.
    pub fn translatable_fallback(&self, key: &str, fallback: &str) -> Text {
        Text::translate(if self.host.translate(key).is_some() { key } else { fallback }, vec![])
    }
}

/// `GuiGraphicsExtractor` with the mouse and the frame's partial tick.
pub struct Gfx<'a, 'h> {
    pub cx: &'a Cx<'h>,
    pub draw: &'a mut dyn DrawContext,
    /// `-1` while a popup hides the mouse from the screen behind it.
    pub mouse_x: i32,
    pub mouse_y: i32,
    pub a: f32,
    pub tooltip: &'a Cell<Option<Text>>,
}

pub fn style() -> TextStyle {
    TextStyle::default()
}

/// `Component.withStyle(ChatFormatting...)` over the text's own style.
pub fn styled(mut text: Text, f: impl FnOnce(&mut TextStyle)) -> Text {
    f(&mut text.style);
    text
}

pub fn colored(text: Text, color: &str) -> Text {
    styled(text, |s| s.color = Some(color.into()))
}

pub fn italic(text: Text) -> Text {
    styled(text, |s| s.italic = Some(true))
}

impl Gfx<'_, '_> {
    pub fn mouse_over(&self, dim: Dim) -> bool {
        dim.contains(self.mouse_x as f64, self.mouse_y as f64)
    }
    fn paint(&mut self, draws: &[GuiDraw]) {
        let _ = self.draw.gui_paint(draws);
    }
    /// `fill(x0, y0, x1, y1, color)`, corners sorted.
    pub fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        self.paint(&[GuiDraw::Fill { x0, y0, x1, y1, color }]);
    }
    pub fn fill_gradient(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, top: u32, bottom: u32) {
        self.paint(&[GuiDraw::FillGradient { x0, y0, x1, y1, top, bottom }]);
    }
    /// `ColorGradientRenderState.createHorizontal`.
    pub fn gradient_horizontal(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, left: u32, right: u32) {
        self.paint(&[
            GuiDraw::Push(vec![PoseOp::Translate(x0 as f32, y1 as f32),
                PoseOp::Rotate(-std::f32::consts::FRAC_PI_2)]),
            GuiDraw::FillGradient { x0: 0, y0: 0, x1: y1 - y0, y1: x1 - x0, top: left, bottom: right },
            GuiDraw::Pop,
        ]);
    }
    /// `outline(x, y, width, height, color)`.
    pub fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        self.fill(x, y, x + w, y + 1, color);
        self.fill(x, y + h - 1, x + w, y + h, color);
        self.fill(x, y + 1, x + 1, y + h - 1, color);
        self.fill(x + w - 1, y + 1, x + w, y + h - 1, color);
    }
    /// `text(font, component, x, y, color, shadow)`.
    pub fn text(&mut self, text: &Text, x: i32, y: i32, color: u32) {
        self.text_shadow(text, x, y, color, true);
    }
    pub fn text_shadow(&mut self, text: &Text, x: i32, y: i32, color: u32, shadow: bool) {
        self.paint(&[GuiDraw::Text { text: text.clone(), x, y, color, shadow }]);
    }
    pub fn centered_text(&mut self, text: &Text, x: i32, y: i32, color: u32) {
        let w = self.cx.width(text);
        self.text(text, x - w / 2, y, color);
    }
    /// `ActiveTextCollector.acceptScrollingWithDefaultCenter`: centred, or scrolling back and
    /// forth when wider than the box.
    pub fn scrolling_text(&mut self, text: &Text, left: i32, right: i32, top: i32, bottom: i32, color: u32) {
        let w = self.cx.width(text);
        let y = (top + bottom - LINE_HEIGHT) / 2 + 1;
        let room = right - left;
        if w > room {
            let over = w - room;
            let seconds = self.cx.host.millis() as f64 / 1000.0;
            let period = (over as f64 * 0.5).max(3.0);
            let e = ((std::f64::consts::FRAC_PI_2 * (std::f64::consts::TAU * seconds / period).cos()).sin()) / 2.0 + 0.5;
            let offset = e * over as f64;
            if self.enable_scissor(left, top, right, bottom) {
                self.text(text, left - offset as i32, y, color);
                self.disable_scissor();
            }
        } else {
            let center = ((left + right) / 2).clamp(left + w / 2, right - w / 2);
            self.centered_text(text, center, y, color);
        }
    }
    /// `blitSprite` of a vanilla widget sprite (`widget/button`).
    pub fn blit_sprite(&mut self, sprite: &str, x: i32, y: i32, w: i32, h: i32) {
        self.draw.gui_nine_slice(&format!("gui/sprites/{sprite}"), Dim::new(x, y, w, h).rect(), 0xFFFF_FFFF);
    }
    /// `blit(GUI_TEXTURED, texture, x, y, u, v, w, h, texW, texH, color)` of a vanilla texture
    /// (`gui/header_separator`), repeating as vanilla's wrapping sampler does.
    #[allow(clippy::too_many_arguments)]
    pub fn blit(&mut self, texture: &str, x: i32, y: i32, uv: [f32; 2], w: i32, h: i32, tex: [i32; 2], color: u32) {
        let mut draws = Vec::new();
        Self::tile(&mut draws, texture, Dim::new(x, y, w, h), uv, tex, color);
        self.paint(&draws);
    }

    // Horizon resets the pose stack on each gui_paint, so the whole separator
    // must be submitted together with its rotation.
    pub fn vertical_separator(&mut self, x: i32, y: i32, height: i32, color: u32) {
        let mut draws = vec![GuiDraw::Push(vec![
            PoseOp::Translate(x as f32, y as f32),
            PoseOp::Rotate(std::f32::consts::FRAC_PI_2),
        ])];
        Self::tile(&mut draws, "gui/footer_separator", Dim::new(0, 0, height, 2), [0.0; 2], [32, 2], color);
        draws.push(GuiDraw::Pop);
        self.paint(&draws);
    }

    fn tile(draws: &mut Vec<GuiDraw>, texture: &str, area: Dim, uv: [f32; 2], tex: [i32; 2], color: u32) {
        let Dim { x, y, width: w, height: h } = area;
        let [tw, th] = tex;
        let (u0, v0) = (uv[0] as i32, uv[1] as i32);
        let mut dy = 0;
        while dy < h {
            let v = (v0 + dy).rem_euclid(th);
            let rows = (th - v).min(h - dy);
            let mut dx = 0;
            while dx < w {
                let u = (u0 + dx).rem_euclid(tw);
                let cols = (tw - u).min(w - dx);
                draws.push(GuiDraw::Blit {
                    texture: texture.to_owned().into(),
                    blend: Blend::Textured,
                    x: x + dx,
                    y: y + dy,
                    w: cols,
                    h: rows,
                    uv: [u as f32, v as f32],
                    src: [cols, rows],
                    tex,
                    color,
                });
                dx += cols;
            }
            dy += rows;
        }
    }
    /// `controller/transparent`, tiled at its 7 pixel tile size.
    pub fn transparent_sprite(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let id = yacl_texture("gui/sprites/controller/transparent");
        let mut draws = Vec::new();
        for dy in (0..h).step_by(7) {
            for dx in (0..w).step_by(7) {
                let (cw, ch) = ((w - dx).min(7), (h - dy).min(7));
                draws.push(GuiDraw::Blit {
                    texture: atlas_name(&id).into(),
                    blend: Blend::Textured,
                    x: x + dx,
                    y: y + dy,
                    w: cw,
                    h: ch,
                    uv: [0.0, 0.0],
                    src: [cw, ch],
                    tex: [7, 7],
                    color: 0xFFFF_FFFF,
                });
            }
        }
        self.paint(&draws);
    }
    /// `controller/colorpicker`: a 236x34 nine slice with a border of 3, stretched as vanilla
    /// tiles it (its middle is one colour).
    pub fn color_picker_sprite(&mut self, x: i32, y: i32, w: i32, h: i32) {
        const SW: i32 = 236;
        const SH: i32 = 34;
        const B: i32 = 3;
        let id = yacl_texture("gui/sprites/controller/colorpicker");
        let cols = [(0, B, 0, B), (B, w - 2 * B, B, SW - 2 * B), (w - B, B, SW - B, B)];
        let rows = [(0, B, 0, B), (B, h - 2 * B, B, SH - 2 * B), (h - B, B, SH - B, B)];
        let mut draws = Vec::new();
        for (dy, ch, v, vh) in rows {
            for (dx, cw, u, uw) in cols {
                draws.push(GuiDraw::Blit {
                    texture: atlas_name(&id).into(),
                    blend: Blend::Textured,
                    x: x + dx,
                    y: y + dy,
                    w: cw,
                    h: ch,
                    uv: [u as f32, v as f32],
                    src: [uw, vh],
                    tex: [SW, SH],
                    color: 0xFFFF_FFFF,
                });
            }
        }
        self.paint(&draws);
    }
    /// A whole texture scaled to `w` x `h` (`ResourceTextureImage`).
    pub fn image(&mut self, id: &Identifier, x: i32, y: i32, w: i32, h: i32) {
        self.paint(&[GuiDraw::Blit {
            texture: atlas_name(id).into(),
            blend: Blend::Textured,
            x,
            y,
            w,
            h,
            uv: [0.0, 0.0],
            src: [w, h],
            tex: [w, h],
            color: 0xFFFF_FFFF,
        }]);
    }
    /// `enableScissor(x0, y0, x1, y1)`; call [`Self::disable_scissor`] only when it says true.
    #[must_use]
    pub fn enable_scissor(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
        self.draw.push_clip(Dim::new(x0, y0, x1 - x0, y1 - y0).rect()).is_ok()
    }
    pub fn disable_scissor(&mut self) {
        let _ = self.draw.pop_clip();
    }

}

// Horizon 26.3 looks up sprites by atlas key, not the resource file path.
fn atlas_name(id: &Identifier) -> String {
    let path = id.path().strip_prefix("textures/").unwrap_or(id.path());
    let path = path.strip_suffix(".png").unwrap_or(path);
    if id.namespace() == "minecraft" { path.to_owned() } else { format!("{}:{path}", id.namespace()) }
}

pub fn yacl_texture(path: &str) -> Identifier {
    identifier(NAMESPACE, &format!("textures/{path}.png"))
}

fn identifier(namespace: &str, path: &str) -> Identifier {
    Identifier::from_parts(namespace, path).expect("a valid texture path")
}
