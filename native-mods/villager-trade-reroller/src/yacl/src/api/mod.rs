//! `dev.isxander.yacl3.api`: options, groups, categories and their builders.
//!
//! The Java builders keep their names in snake case. Differences forced by Rust: a value type is
//! cloned out of an option instead of shared, a controller is handed its option when it makes its
//! widget instead of holding it, and `controller(...)` takes the finished controller.

mod list;
mod option;
mod state;

pub use list::*;
pub use option::*;
pub use state::*;

use std::cell::RefCell;
use std::rc::Rc;

use mod_api::{Identifier, Text};

use crate::gfx::Gfx;

/// `ImageRenderer`: what a description shows above its text.
pub trait ImageRenderer {
    /// Draws at `x`, `y`, `width` wide; answers the height it used.
    fn render(&self, g: &mut Gfx, x: i32, y: i32, width: i32) -> i32;
    fn tick(&self) {}
}

/// `ResourceTextureImage` over a whole texture file (`assets/<namespace>/<path>`).
pub struct TextureImage {
    pub id: Identifier,
    pub width: i32,
    pub height: i32,
}

impl ImageRenderer for TextureImage {
    fn render(&self, g: &mut Gfx, x: i32, y: i32, width: i32) -> i32 {
        let height = (self.height as f32 * (width as f32 / self.width as f32)) as i32;
        g.image(&self.id, x, y, width, height);
        height
    }
}

/// `OptionDescription`.
#[derive(Clone)]
pub struct OptionDescription {
    pub text: Text,
    pub image: Option<Rc<dyn ImageRenderer>>,
}

impl Default for OptionDescription {
    fn default() -> Self {
        OptionDescription { text: Text::literal(""), image: None }
    }
}

impl OptionDescription {
    /// `OptionDescription.of(Component...)`: the lines joined by new lines.
    pub fn of(lines: impl IntoIterator<Item = Text>) -> Self {
        Self::create_builder().text(lines).build()
    }
    pub fn create_builder() -> OptionDescriptionBuilder {
        OptionDescriptionBuilder { lines: Vec::new(), image: None }
    }
}

pub struct OptionDescriptionBuilder {
    lines: Vec<Text>,
    image: Option<Rc<dyn ImageRenderer>>,
}

impl OptionDescriptionBuilder {
    pub fn text(mut self, lines: impl IntoIterator<Item = Text>) -> Self {
        self.lines.extend(lines);
        self
    }
    pub fn image(self, id: Identifier, width: i32, height: i32) -> Self {
        self.custom_image(Rc::new(TextureImage { id, width, height }))
    }
    pub fn custom_image(mut self, image: Rc<dyn ImageRenderer>) -> Self {
        self.image = Some(image);
        self
    }
    pub fn build(self) -> OptionDescription {
        let mut text = Text::literal("");
        for (i, line) in self.lines.into_iter().enumerate() {
            if i > 0 {
                text = text.append(Text::literal("\n"));
            }
            text = text.append(line);
        }
        OptionDescription { text, image: self.image }
    }
}

/// `OptionFlag`: what saving an option also needs (`RELOAD_CHUNKS`, `GAME_RESTART`...). The mod
/// supplies the action, as only it holds the calls.
#[derive(Clone)]
pub struct OptionFlag {
    pub id: &'static str,
    pub accept: Rc<dyn Fn()>,
}

/// `OptionGroup`, or a `ListOption` standing as one.
#[derive(Clone)]
pub enum Group {
    Options(Rc<OptionGroup>),
    List(Rc<dyn AnyListOption>),
}

impl Group {
    pub fn name(&self) -> Text {
        match self {
            Group::Options(g) => g.name.clone(),
            Group::List(l) => l.name(),
        }
    }
    pub fn description(&self) -> OptionDescription {
        match self {
            Group::Options(g) => g.description.clone(),
            Group::List(l) => l.description(),
        }
    }
    pub fn collapsed(&self) -> bool {
        match self {
            Group::Options(g) => g.collapsed,
            Group::List(l) => l.collapsed(),
        }
    }
    pub fn is_root(&self) -> bool {
        matches!(self, Group::Options(g) if g.root)
    }
}

pub struct OptionGroup {
    pub name: Text,
    pub description: OptionDescription,
    pub options: Vec<Rc<dyn AnyOption>>,
    pub collapsed: bool,
    pub root: bool,
}

impl OptionGroup {
    pub fn create_builder() -> OptionGroupBuilder {
        OptionGroupBuilder(OptionGroup {
            name: Text::literal(""),
            description: OptionDescription::default(),
            options: Vec::new(),
            collapsed: false,
            root: false,
        })
    }
}

pub struct OptionGroupBuilder(OptionGroup);

impl OptionGroupBuilder {
    pub fn name(mut self, name: Text) -> Self {
        self.0.name = name;
        self
    }
    pub fn description(mut self, description: OptionDescription) -> Self {
        self.0.description = description;
        self
    }
    pub fn option(mut self, option: Rc<dyn AnyOption>) -> Self {
        self.0.options.push(option);
        self
    }
    pub fn options(mut self, options: impl IntoIterator<Item = Rc<dyn AnyOption>>) -> Self {
        self.0.options.extend(options);
        self
    }
    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.0.collapsed = collapsed;
        self
    }
    pub fn build(self) -> Group {
        assert!(!self.0.options.is_empty(), "`options` must not be empty to build `OptionGroup`");
        Group::Options(Rc::new(self.0))
    }
}

/// `ConfigCategory`, one tab. `placeholder` is `PlaceholderCategory`: choosing its tab runs it
/// instead of showing options.
pub struct ConfigCategory {
    pub name: Text,
    pub tooltip: Text,
    pub groups: Vec<Group>,
    pub placeholder: Option<Rc<dyn Fn()>>,
}

impl ConfigCategory {
    pub fn create_builder() -> ConfigCategoryBuilder {
        ConfigCategoryBuilder { name: Text::literal(""), tooltip: Vec::new(), root: Vec::new(), groups: Vec::new(), placeholder: None }
    }
}

pub struct ConfigCategoryBuilder {
    name: Text,
    tooltip: Vec<Text>,
    root: Vec<Rc<dyn AnyOption>>,
    groups: Vec<Group>,
    placeholder: Option<Rc<dyn Fn()>>,
}

impl ConfigCategoryBuilder {
    pub fn name(mut self, name: Text) -> Self {
        self.name = name;
        self
    }
    pub fn tooltip(mut self, lines: impl IntoIterator<Item = Text>) -> Self {
        self.tooltip.extend(lines);
        self
    }
    /// An option of the category's nameless root group, shown before the other groups.
    pub fn option(mut self, option: Rc<dyn AnyOption>) -> Self {
        self.root.push(option);
        self
    }
    pub fn group(mut self, group: Group) -> Self {
        self.groups.push(group);
        self
    }
    pub fn placeholder(mut self, open: Rc<dyn Fn()>) -> Self {
        self.placeholder = Some(open);
        self
    }
    pub fn build(self) -> ConfigCategory {
        let mut groups = Vec::new();
        if !self.root.is_empty() {
            groups.push(Group::Options(Rc::new(OptionGroup {
                name: Text::literal(""),
                description: OptionDescription::default(),
                options: self.root,
                collapsed: false,
                root: true,
            })));
        }
        groups.extend(self.groups);
        assert!(!groups.is_empty() || self.placeholder.is_some(), "at least one option must be added to build `ConfigCategory`");
        ConfigCategory { name: self.name, tooltip: OptionDescription::of(self.tooltip).text, groups, placeholder: self.placeholder }
    }
}

/// `YetAnotherConfigLib`: the whole config; [`crate::gui::YaclScreen`] shows it.
pub struct YetAnotherConfigLib {
    pub title: Text,
    pub categories: Vec<ConfigCategory>,
    pub save_function: Rc<dyn Fn()>,
}

impl YetAnotherConfigLib {
    pub fn create_builder() -> YetAnotherConfigLibBuilder {
        YetAnotherConfigLibBuilder { title: Text::literal(""), categories: Vec::new(), save: Rc::new(|| {}) }
    }
    /// `OptionUtils.forEachOptions`: a list option counts as one option.
    pub fn for_each_option(&self, mut f: impl FnMut(&Rc<dyn AnyOption>)) {
        self.consume_options(|o| {
            f(o);
            false
        });
    }
    /// `OptionUtils.consumeOptions`: stops when `f` says true.
    pub fn consume_options(&self, mut f: impl FnMut(&Rc<dyn AnyOption>) -> bool) {
        for group in self.categories.iter().flat_map(|c| &c.groups) {
            match group {
                Group::List(list) => {
                    if f(&list.clone().as_any_option()) {
                        return;
                    }
                }
                Group::Options(g) => {
                    if g.options.iter().any(&mut f) {
                        return;
                    }
                }
            }
        }
    }
}

pub struct YetAnotherConfigLibBuilder {
    title: Text,
    categories: Vec<ConfigCategory>,
    save: Rc<dyn Fn()>,
}

impl YetAnotherConfigLibBuilder {
    pub fn title(mut self, title: Text) -> Self {
        self.title = title;
        self
    }
    pub fn category(mut self, category: ConfigCategory) -> Self {
        self.categories.push(category);
        self
    }
    pub fn save(mut self, save: impl Fn() + 'static) -> Self {
        self.save = Rc::new(save);
        self
    }
    pub fn build(self) -> YetAnotherConfigLib {
        assert!(!self.categories.is_empty(), "`categories` must not be empty to build `YetAnotherConfigLib`");
        YetAnotherConfigLib { title: self.title, categories: self.categories, save_function: self.save }
    }
}

/// `YACLConfig`: `config/yacl.json5`, the library's own file, shared by every mod that uses it.
pub mod yacl_config {
    use super::RefCell;
    use mod_api::{ClientHost, ConfigPath};

    const FILE: &str = "yacl.json5";

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct YaclConfig {
        pub show_color_picker_indicator: bool,
        pub preload_complex_image_formats: bool,
    }

    thread_local!(static CONFIG: RefCell<Option<YaclConfig>> = const { RefCell::new(None) });

    pub fn instance(host: &dyn ClientHost) -> YaclConfig {
        if let Some(c) = CONFIG.with_borrow(|c| *c) {
            return c;
        }
        let text = ConfigPath::new(FILE)
            .ok()
            .and_then(|p| host.config_files().read(&p).ok())
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default();
        let c = parse(&text);
        CONFIG.set(Some(c));
        c
    }

    /// The two booleans of the file, whatever comments and quoting surround them.
    pub(crate) fn parse(text: &str) -> YaclConfig {
        let get = |key: &str, default: bool| {
            text.lines()
                .map(|l| l.trim().trim_start_matches(['"', '\'']))
                .find_map(|l| l.strip_prefix(key))
                .map(|rest| rest.trim_start_matches(['"', '\'']).trim_start().trim_start_matches(':').trim())
                .map_or(default, |v| v.starts_with("true"))
        };
        YaclConfig {
            show_color_picker_indicator: get("showColorPickerIndicator", true),
            preload_complex_image_formats: get("preloadComplexImageFormats", false),
        }
    }

    pub(crate) fn write(c: YaclConfig) -> String {
        format!(
            "{{\n\t// Show the flashing colour picker hint (auto disables after first use)\n\tshowColorPickerIndicator: {},\n\t// Load .webp and .gif during Minecraft resource reload instead of on-demand (can decrease startup time)\n\tpreloadComplexImageFormats: {}\n}}",
            c.show_color_picker_indicator, c.preload_complex_image_formats
        )
    }

    pub fn save(host: &dyn ClientHost, c: YaclConfig) {
        CONFIG.set(Some(c));
        if let Ok(path) = ConfigPath::new(FILE) {
            let _ = host.config_files().write(&path, write(c).as_bytes());
        }
    }
}

#[cfg(test)]
mod tests;
