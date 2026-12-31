//! `OptionListWidget` over vanilla's `AbstractSelectionList`: groups, options, scrolling, search.

use std::rc::Rc;

use mod_api::Text;

use super::{Button, OptionDescriptionWidget};
use crate::api::{AnyListOption, AnyOption, ConfigCategory, Group, OptionDescription};
use crate::controllers::{WHITE, Widget};
use crate::gfx::{Cx, Dim, Gfx, KeyEvent, LINE_HEIGHT, MOUSE_LEFT, MOUSE_MIDDLE, MouseEvent, colored, italic};

const SCROLLBAR_WIDTH: i32 = 6;
const SCROLL_RATE: f64 = 10.0;
const Y_PADDING: i32 = 6;

/// Which child of an entry has the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Widget,
    ResetOption,
    Expand,
    Add,
    ResetList,
}

struct ListButtons {
    list: Rc<dyn AnyListOption>,
    add: Button,
    reset: Button,
    /// The list's `refresh_version` its entries were made at.
    version: u64,
}

/// A group, and its `GroupSeparatorEntry` or `ListGroupSeparatorEntry` unless it is the root.
struct GroupState {
    group: Group,
    /// Lower case, for the search.
    name_string: String,
    wrapped_name: Vec<Text>,
    expanded: bool,
    expand: Button,
    list: Option<ListButtons>,
}

enum Kind {
    Option { option: Rc<dyn AnyOption>, widget: Box<dyn Widget>, reset: Option<Button> },
    Separator,
    EmptyList,
    /// Better Clouds' empty entry at the end.
    Padding(i32),
}

struct Entry {
    id: u64,
    group: usize,
    kind: Kind,
    y: i32,
    height: i32,
    /// `searchQueryMatches`.
    matches: bool,
}

pub struct OptionListWidget {
    pub dim: Dim,
    /// The row that new widgets are made for: a pixel wider than the rows, as in Java, where the
    /// list is first made that much wider.
    widget_row: Dim,
    groups: Vec<GroupState>,
    entries: Vec<Entry>,
    scroll: f64,
    query: String,
    focused: Option<(u64, Part)>,
    dragging: bool,
    scrolling: bool,
    drag_y: f64,
    next_id: u64,
}

impl OptionListWidget {
    /// `width` is the constructor's; the list then gets the size `dim`.
    pub fn new(cx: &Cx, category: &ConfigCategory, width: i32, dim: Dim) -> Self {
        let row_width = width - SCROLLBAR_WIDTH - 20;
        let widget_row = Dim::new(width / 2 - row_width / 2 - SCROLLBAR_WIDTH, 0, row_width, 20);
        let mut list = OptionListWidget {
            dim,
            widget_row,
            groups: Vec::new(),
            entries: Vec::new(),
            scroll: 0.0,
            query: String::new(),
            focused: None,
            dragging: false,
            scrolling: false,
            drag_y: 0.0,
            next_id: 0,
        };
        for group in &category.groups {
            list.add_group(cx, group);
        }
        let padding = cx.overrides.end_padding();
        if padding > 0 {
            let last = list.groups.len().saturating_sub(1);
            let entry = list.entry(last, Kind::Padding(padding));
            list.entries.push(entry);
        }
        list.update_heights(cx);
        list
    }
    fn add_group(&mut self, cx: &Cx, group: &Group) {
        let index = self.groups.len();
        let list = match group {
            Group::List(list) => {
                let x = self.widget_row.x_limit() - 20;
                Some(ListButtons {
                    list: list.clone(),
                    add: Button::plain(Dim::new(x - 20, -50, 20, 20), Text::literal("+"))
                        .with_tooltip(Text::translate("yacl.list.add_top", vec![])),
                    reset: Button::reset(Dim::new(x, -50, 20, 20), group.name()),
                    version: list.refresh_version(),
                })
            }
            Group::Options(_) => None,
        };
        let mut expanded = !group.collapsed();
        if let Some(l) = &list
            && !l.list.available()
            && !l.list.force_expanded()
        {
            expanded = false;
        }
        self.groups.push(GroupState {
            name_string: cx.string(&group.name()).to_lowercase(),
            wrapped_name: cx.split(&group.name(), self.widget_row.width - 45),
            expanded,
            expand: Button::low_profile(Dim::new(0, 0, 20, 20), Text::literal("")),
            group: group.clone(),
            list,
        });
        if !group.is_root() {
            let entry = self.entry(index, Kind::Separator);
            self.entries.push(entry);
        }
        let options = self.option_entries(cx, index);
        self.entries.extend(options);
    }
    fn entry(&mut self, group: usize, kind: Kind) -> Entry {
        self.next_id += 1;
        Entry { id: self.next_id, group, kind, y: 0, height: 0, matches: true }
    }
    /// The entries under a group's heading.
    fn option_entries(&mut self, cx: &Cx, group: usize) -> Vec<Entry> {
        let options: Vec<Rc<dyn AnyOption>> = match &self.groups[group].group {
            Group::Options(g) => g.options.clone(),
            Group::List(l) => {
                let entries = l.options();
                if entries.is_empty() {
                    return vec![self.entry(group, Kind::EmptyList)];
                }
                entries.into_iter().map(|e| e as Rc<dyn AnyOption>).collect()
            }
        };
        options
            .into_iter()
            .map(|option| {
                let mut widget = option.provide_widget(cx, self.widget_row);
                let reset = (option.can_reset_to_default() && widget.can_reset()).then(|| {
                    let dim = widget.dim().expanded(-20, 0);
                    widget.set_dimension(cx, dim);
                    Button::reset(Dim::new(widget.dim().x_limit(), -50, 20, 20), option.name())
                });
                self.entry(group, Kind::Option { option, widget, reset })
            })
            .collect()
    }
    /// `refreshListEntries`, for the lists whose entries changed since.
    fn refresh_lists(&mut self, cx: &Cx) {
        for g in 0..self.groups.len() {
            let Some(l) = &mut self.groups[g].list else { continue };
            let version = l.list.refresh_version();
            if std::mem::replace(&mut l.version, version) == version {
                continue;
            }
            self.entries.retain(|e| e.group != g || matches!(e.kind, Kind::Separator | Kind::Padding(_)));
            let at = self.entries.iter().position(|e| e.group == g && matches!(e.kind, Kind::Separator)).map_or(0, |i| i + 1);
            let new = self.option_entries(cx, g);
            self.entries.splice(at..at, new);
            if let Some((id, _)) = self.focused
                && !self.entries.iter().any(|e| e.id == id)
            {
                self.focused = None;
            }
        }
    }
    fn viewable(&self, e: &Entry) -> bool {
        e.matches && (matches!(e.kind, Kind::Separator | Kind::Padding(_)) || self.groups[e.group].expanded)
    }
    fn update_heights(&mut self, cx: &Cx) {
        for i in 0..self.entries.len() {
            let e = &self.entries[i];
            let height = if !self.viewable(e) {
                0
            } else {
                match &e.kind {
                    Kind::Option { widget, reset, .. } => widget.dim().height.max(if reset.is_some() { 20 } else { 0 }) + 2,
                    Kind::Separator => {
                        let lines = self.groups[e.group].wrapped_name.len().max(1) as i32;
                        lines * LINE_HEIGHT + (Y_PADDING + cx.overrides.group_padding()) * 2
                    }
                    Kind::EmptyList => 11,
                    Kind::Padding(h) => *h,
                }
            };
            self.entries[i].height = height;
        }
        self.reposition();
    }
    fn content_height(&self) -> i32 {
        self.entries.iter().map(|e| e.height).sum::<i32>() + 4
    }
    fn max_scroll(&self) -> i32 {
        (self.content_height() - self.dim.height).max(0)
    }
    fn set_scroll(&mut self, scroll: f64) {
        self.scroll = scroll;
        self.reposition();
    }
    fn reposition(&mut self) {
        self.scroll = self.scroll.clamp(0.0, self.max_scroll() as f64);
        let mut y = self.dim.y + 2 - self.scroll as i32;
        for e in &mut self.entries {
            e.y = y;
            y += e.height;
        }
    }
    fn row(&self) -> Dim {
        let width = self.dim.width - SCROLLBAR_WIDTH - 20;
        Dim::new(self.dim.x + self.dim.width / 2 - width / 2 - SCROLLBAR_WIDTH, 0, width, 0)
    }
    fn entry_at(&self, x: f64, y: f64) -> Option<usize> {
        let row = self.row();
        if !self.dim.contains(x, y) || x < row.x as f64 || x > row.x_limit() as f64 {
            return None;
        }
        self.entries.iter().position(|e| y >= e.y as f64 && y < (e.y + e.height) as f64)
    }
    pub fn has_search(&self) -> bool {
        self.entries.iter().any(|e| e.matches)
    }
    pub fn update_search_query(&mut self, cx: &Cx, query: &str) {
        self.query = query.into();
        for i in 0..self.entries.len() {
            let e = &self.entries[i];
            self.entries[i].matches = query.is_empty()
                || match &e.kind {
                    Kind::Option { widget, .. } => self.groups[e.group].name_string.contains(query) || widget.matches_search(cx, query),
                    Kind::EmptyList => self.groups[e.group].name_string.contains(query),
                    Kind::Separator | Kind::Padding(_) => false,
                };
        }
        for i in 0..self.entries.len() {
            if matches!(self.entries[i].kind, Kind::Separator) && !query.is_empty() {
                let g = self.entries[i].group;
                self.entries[i].matches =
                    self.entries.iter().any(|e| e.group == g && e.matches && !matches!(e.kind, Kind::Padding(_)));
            }
        }
        for g in 0..self.groups.len() {
            self.set_expanded(g, true);
        }
        self.update_heights(cx);
    }
    fn set_expanded(&mut self, group: usize, expanded: bool) {
        let g = &mut self.groups[group];
        if let Some(l) = &g.list {
            let expanded = expanded && l.list.available();
            if expanded || !l.list.force_expanded() {
                g.expanded = expanded;
            }
        } else {
            g.expanded = expanded;
        }
    }
    fn update_buttons(&mut self) {
        for g in &mut self.groups {
            g.expand.message = Text::literal(if g.expanded { "\u{25BC}" } else { "\u{25B6}" });
            if let Some(l) = &mut g.list {
                g.expand.active = l.list.available();
                l.add.active = g.expand.active && l.list.number_of_entries() < l.list.maximum_number_of_entries();
                l.reset.active = l.list.available() && !l.list.is_pending_value_default();
            }
        }
        for e in &mut self.entries {
            if let Kind::Option { option, reset: Some(reset), .. } = &mut e.kind {
                reset.active = !option.is_pending_value_default() && option.available();
            }
        }
    }
    fn scrollbar(&self) -> Option<(i32, i32, i32)> {
        let max = self.max_scroll();
        if max <= 0 {
            return None;
        }
        let h = self.dim.height;
        let thumb = (h * h / self.content_height()).clamp(32, h - 8);
        let y = (self.scroll as i32 * (h - thumb) / max + self.dim.y).max(self.dim.y);
        Some((self.row().x_limit() + 8, y, thumb))
    }

    pub fn render(&mut self, g: &mut Gfx, description: &mut OptionDescriptionWidget) {
        self.refresh_lists(g.cx);
        self.update_buttons();
        self.update_heights(g.cx);
        let hovered = self.entry_at(g.mouse_x as f64, g.mouse_y as f64);
        let d = self.dim;
        let row = self.row();
        let clipped = g.enable_scissor(d.x, d.y, d.x_limit(), d.y_limit());
        for i in 0..self.entries.len() {
            let e = &mut self.entries[i];
            if e.height == 0 || e.y + e.height < d.y || e.y > d.y_limit() {
                // Its popup still follows the row, and closes once that is out of view.
                if let Kind::Option { widget, .. } = &mut e.kind
                    && widget.popup_visible()
                {
                    let dim = widget.dim().with_y(e.y);
                    widget.set_dimension(g.cx, dim);
                }
                continue;
            }
            let state = &mut self.groups[e.group];
            match &mut e.kind {
                Kind::Option { option, widget, reset } => {
                    if widget.is_label() {
                        g.cx.overrides.before_label(g, widget.dim());
                    }
                    let dim = widget.dim().with_y(e.y);
                    widget.set_dimension(g.cx, dim);
                    widget.render(g);
                    if let Some(reset) = reset {
                        reset.dim.y = e.y;
                        reset.render(g);
                    }
                    if hovered == Some(i) {
                        description.set(g.cx, option.name(), option.description());
                    }
                }
                Kind::Separator => {
                    g.cx.overrides.before_group(g, Dim::new(row.x, e.y, row.width, e.height));
                    let button_y = e.y + e.height / 2 - 10 + 1;
                    state.expand.dim = Dim::new(row.x, button_y, 20, 20);
                    state.expand.render(g);
                    let mut y = e.y + Y_PADDING + g.cx.overrides.group_padding();
                    for line in &state.wrapped_name {
                        g.centered_text(line, row.x + row.width / 2, y, WHITE);
                        y += LINE_HEIGHT;
                    }
                    if hovered == Some(i) {
                        description.set(g.cx, state.group.name(), state.group.description());
                    }
                    if let Some(l) = &mut state.list {
                        l.reset.dim.y = button_y;
                        l.add.dim.y = button_y;
                        l.reset.render(g);
                        l.add.render(g);
                    }
                }
                Kind::EmptyList => {
                    let text = italic(colored(Text::translate("yacl.list.empty", vec![]), "dark_gray"));
                    g.centered_text(&text, row.x + row.width / 2, e.y, WHITE);
                }
                Kind::Padding(_) => {}
            }
        }
        if clipped {
            g.disable_scissor();
        }
        let world = if g.cx.in_world { "inworld_" } else { "" };
        g.blit(&format!("gui/{world}header_separator"), d.x, d.y - 2, [0.0, 0.0], d.width, 2, [32, 2], WHITE);
        g.blit(&format!("gui/{world}footer_separator"), d.x, d.y_limit(), [0.0, 0.0], d.width, 2, [32, 2], WHITE);
        if let Some((x, y, thumb)) = self.scrollbar() {
            g.blit_sprite("widget/scroller_background", x, d.y, SCROLLBAR_WIDTH, d.height);
            g.blit_sprite("widget/scroller", x, y, SCROLLBAR_WIDTH, thumb);
        }
    }

    fn button(&mut self, index: usize, part: Part) -> Option<&mut Button> {
        let e = &mut self.entries[index];
        let state = &mut self.groups[e.group];
        match (part, &mut e.kind) {
            (Part::ResetOption, Kind::Option { reset, .. }) => reset.as_mut(),
            (Part::Expand, _) => Some(&mut state.expand),
            (Part::Add, _) => state.list.as_mut().map(|l| &mut l.add),
            (Part::ResetList, _) => state.list.as_mut().map(|l| &mut l.reset),
            _ => None,
        }
    }
    fn widget(&mut self, index: usize) -> Option<&mut Box<dyn Widget>> {
        match &mut self.entries[index].kind {
            Kind::Option { widget, .. } => Some(widget),
            _ => None,
        }
    }
    /// The entry's children, in the order the mouse and Tab try them.
    fn parts(&self, index: usize) -> &'static [Part] {
        let e = &self.entries[index];
        match &e.kind {
            Kind::Option { reset: Some(_), .. } => &[Part::Widget, Part::ResetOption],
            Kind::Option { .. } => &[Part::Widget],
            Kind::Separator if self.groups[e.group].list.is_some() => &[Part::Expand, Part::Add, Part::ResetList],
            Kind::Separator => &[Part::Expand],
            _ => &[],
        }
    }
    fn press(&mut self, index: usize, part: Part) {
        let group = self.entries[index].group;
        match part {
            Part::Expand => self.set_expanded(group, !self.groups[group].expanded),
            Part::Add => {
                if let Some(l) = &self.groups[group].list {
                    l.list.insert_new_entry();
                }
                self.set_expanded(group, true);
            }
            Part::ResetList => {
                if let Some(l) = &self.groups[group].list {
                    l.list.request_set_default();
                }
            }
            Part::ResetOption => {
                if let Kind::Option { option, .. } = &self.entries[index].kind {
                    option.request_set_default();
                }
            }
            Part::Widget => {}
        }
    }
    pub(super) fn editing_text(&self) -> bool {
        self.entries.iter().any(|entry| {
            matches!(&entry.kind, Kind::Option { widget, .. } if widget.editing_text())
        })
    }
    fn focused_index(&self) -> Option<(usize, Part)> {
        let (id, part) = self.focused?;
        self.entries.iter().position(|e| e.id == id).map(|i| (i, part))
    }
    pub fn clear_focus(&mut self, cx: &Cx) {
        if let Some((i, part)) = self.focused_index() {
            match self.button(i, part) {
                Some(b) => b.focused = false,
                None => {
                    if let Some(w) = self.widget(i) {
                        w.set_focused(cx, false);
                    }
                }
            }
        }
        self.focused = None;
        self.dragging = false;
    }
    fn focus(&mut self, cx: &Cx, index: usize, part: Part, description: &mut OptionDescriptionWidget) {
        let id = self.entries[index].id;
        if self.focused != Some((id, part)) {
            self.clear_focus(cx);
            self.focused = Some((id, part));
        }
        match self.button(index, part) {
            Some(b) => b.focused = true,
            None => {
                if let Some(w) = self.widget(index) {
                    w.set_focused(cx, true);
                }
            }
        }
        match &self.entries[index].kind {
            Kind::Option { option, .. } => description.set(cx, option.name(), option.description()),
            _ => {
                let group = &self.groups[self.entries[index].group].group;
                let (name, text): (Text, OptionDescription) = (group.name(), group.description());
                description.set(cx, name, text);
            }
        }
    }

    pub fn mouse_clicked(&mut self, cx: &Cx, e: &MouseEvent, description: &mut OptionDescriptionWidget) -> bool {
        self.refresh_lists(cx);
        self.update_buttons();
        self.update_heights(cx);
        let at = self.entry_at(e.x, e.y);
        for i in 0..self.entries.len() {
            if Some(i) != at
                && let Some(w) = self.widget(i)
            {
                w.unfocus(cx);
            }
        }
        if e.button > MOUSE_MIDDLE {
            return false;
        }
        self.scrolling = self
            .scrollbar()
            .is_some_and(|(x, _, _)| Dim::new(x, self.dim.y, SCROLLBAR_WIDTH, self.dim.height).contains(e.x, e.y));
        self.drag_y = e.y;
        if self.scrolling {
            return true;
        }
        let Some(index) = at else { return false };
        let under = self.parts(index).iter().copied().find(|&part| match self.button(index, part) {
            Some(b) => b.is_mouse_over(e.x, e.y),
            None => self.widget(index).is_some_and(|w| w.is_mouse_over(e.x, e.y)),
        });
        let Some(part) = under else { return false };
        let clicked = match self.button(index, part) {
            Some(b) => b.mouse_clicked(cx, e),
            None => self.widget(index).is_some_and(|w| w.mouse_clicked(cx, e)),
        };
        if clicked {
            self.focus(cx, index, part, description);
            self.press(index, part);
        }
        self.dragging = true;
        true
    }
    pub fn mouse_released(&mut self, cx: &Cx, e: &MouseEvent) {
        self.scrolling = false;
        if std::mem::take(&mut self.dragging)
            && e.button == MOUSE_LEFT
            && let Some((i, Part::Widget)) = self.focused_index()
            && let Some(w) = self.widget(i)
        {
            w.mouse_released(cx, e);
        }
    }
    pub fn mouse_dragged(&mut self, cx: &Cx, e: &MouseEvent) -> bool {
        let dy = e.y - std::mem::replace(&mut self.drag_y, e.y);
        if self.dragging {
            return match self.focused_index() {
                Some((i, Part::Widget)) => self.widget(i).is_some_and(|w| w.mouse_dragged(cx, e)),
                _ => false,
            };
        }
        let (true, Some((_, _, thumb))) = (self.scrolling, self.scrollbar()) else { return false };
        let max = self.max_scroll() as f64;
        if e.y < self.dim.y as f64 {
            self.set_scroll(0.0);
        } else if e.y > self.dim.y_limit() as f64 {
            self.set_scroll(max);
        } else {
            let factor = (max.max(1.0) / (self.dim.height - thumb) as f64).max(1.0);
            self.set_scroll(self.scroll + dy * factor);
        }
        true
    }
    pub fn mouse_scrolled(&mut self, cx: &Cx, x: f64, y: f64, vertical: f64) {
        self.set_scroll(self.scroll - vertical * SCROLL_RATE);
        for i in 0..self.entries.len() {
            if self.viewable(&self.entries[i])
                && let Some(w) = self.widget(i)
                && w.mouse_scrolled(cx, x, y, vertical)
            {
                break;
            }
        }
    }
    pub fn key_pressed(&mut self, cx: &Cx, e: &KeyEvent) -> bool {
        self.refresh_lists(cx);
        self.update_buttons();
        for i in 0..self.entries.len() {
            let focused = self.focused_index().filter(|f| f.0 == i).map(|f| f.1);
            if let Some(part) = focused.filter(|p| *p != Part::Widget) {
                if self.button(i, part).is_some_and(|b| b.key_pressed(cx, e)) {
                    self.press(i, part);
                    return true;
                }
            } else if self.widget(i).is_some_and(|w| w.key_pressed(cx, e)) {
                return true;
            }
        }
        false
    }
    pub fn char_typed(&mut self, cx: &Cx, c: char) -> bool {
        self.refresh_lists(cx);
        (0..self.entries.len()).any(|i| self.widget(i).is_some_and(|w| w.char_typed(cx, c)))
    }

    fn can_focus(&mut self, index: usize, part: Part) -> bool {
        match self.button(index, part) {
            Some(b) => b.active,
            None => self.widget(index).is_some_and(|w| w.focusable()),
        }
    }
    /// Tab to the next child, in this list. False past its end.
    pub fn focus_next(&mut self, cx: &Cx, forward: bool, description: &mut OptionDescriptionWidget) -> bool {
        self.refresh_lists(cx);
        self.update_buttons();
        let from = self.focused_index();
        if let Some((i, Part::Widget)) = from
            && self.widget(i).is_some_and(|w| w.focus_next(cx, forward))
        {
            return true;
        }
        let mut stops: Vec<(usize, Part)> = (0..self.entries.len())
            .filter(|&i| self.viewable(&self.entries[i]))
            .flat_map(|i| self.parts(i).iter().map(move |&p| (i, p)))
            .collect();
        if !forward {
            stops.reverse();
        }
        let start = from.and_then(|f| stops.iter().position(|&s| s == f)).map_or(0, |i| i + 1);
        for &(i, part) in &stops[start..] {
            if self.can_focus(i, part) {
                self.clear_focus(cx);
                if part == Part::Widget
                    && let Some(w) = self.widget(i)
                {
                    w.focus_next(cx, forward);
                }
                self.focus(cx, i, part, description);
                self.scroll_to_entry(i);
                return true;
            }
        }
        false
    }
    /// An arrow key the focused child did not take: up and down to the same child of the next
    /// entry, left and right within the entry. False when there is nowhere to go.
    pub fn focus_arrow(&mut self, cx: &Cx, key: &str, description: &mut OptionDescriptionWidget) -> bool {
        self.update_buttons();
        let from = self.focused_index();
        let column = from.map_or(0, |(i, part)| self.parts(i).iter().position(|&p| p == part).unwrap_or(0));
        let target = match key {
            "left" | "right" => from.and_then(|(i, _)| {
                let to = if key == "left" { column.checked_sub(1)? } else { column + 1 };
                let part = *self.parts(i).get(to)?;
                self.can_focus(i, part).then_some((i, part))
            }),
            "up" | "down" => {
                let mut order: Vec<usize> = (0..self.entries.len()).collect();
                if key == "up" {
                    order.reverse();
                }
                let start = from.and_then(|f| order.iter().position(|&i| i == f.0)).map_or(0, |i| i + 1);
                order[start..].iter().find_map(|&i| {
                    if !self.viewable(&self.entries[i]) {
                        return None;
                    }
                    let parts = self.parts(i);
                    let part = *parts.get(column.min(parts.len().checked_sub(1)?))?;
                    let part = if self.can_focus(i, part) { part } else { parts[0] };
                    self.can_focus(i, part).then_some((i, part))
                })
            }
            _ => None,
        };
        let Some((i, part)) = target else { return false };
        self.focus(cx, i, part, description);
        self.scroll_to_entry(i);
        true
    }
    fn scroll_to_entry(&mut self, index: usize) {
        let e = &self.entries[index];
        let above = e.y - self.dim.y - 2;
        let below = self.dim.y_limit() - e.y - e.height - 2;
        if above < 0 {
            self.set_scroll(self.scroll + above as f64);
        }
        if below < 0 {
            self.set_scroll(self.scroll - below as f64);
        }
    }
    /// The widget whose popup is open.
    pub fn popup_owner(&mut self) -> Option<&mut Box<dyn Widget>> {
        self.entries.iter_mut().find_map(|e| match &mut e.kind {
            Kind::Option { widget, .. } if widget.popup_visible() => Some(widget),
            _ => None,
        })
    }
}
