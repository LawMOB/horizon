//! Client-side named waypoints for Horizon.
//!
//! Waypoint data is stored in the mod's own data folder, scoped by save/server
//! and dimension. This source is compiled into horizon-mod-host through
//! native-mods/mod.rs and uses the current checkout's public native mod API.

use mod_api::client::hud_layout::PoseOp;
use mod_api::client::widgets::{Button, Outcome, TextField, WidgetId, Widgets};
use mod_api::{
    ClientHost, ClientTickPreEvent, ConfigFileError, ConfigPath, DrawContext, Flow, GuiDraw,
    GuiRenderPostEvent, Hooks, KeyRegistration, Registrar, RegistrationContext,
    ScreenCharTypedPreEvent, ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent,
    ScreenMouseButtonReleasedPreEvent, ScreenMouseDraggedPreEvent, ScreenRenderPostEvent, Text,
};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

mod animation;
mod gui;
mod deaths;
use gui::{Action, WaypointScreen};

const MOD_ID: &str = "horizon_waypoints";
const SCREEN_ID: &str = MOD_ID;
const OPEN_KEY: &str = "open";
const MAX_POINTS: usize = 128;
const MAX_UNDO: usize = 32;

const OVERWORLD: &str = "minecraft:overworld";
const NETHER: &str = "minecraft:the_nether";
const THE_END: &str = "minecraft:the_end";

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Waypoint {
    #[serde(default)]
    id: u64,
    #[serde(default = "default_name")]
    name: String,
    pos: [i32; 3],
    #[serde(default = "default_color")]
    color: u32,
    #[serde(default = "default_size")]
    size: f32,
    #[serde(default = "default_icon")]
    icon: String,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    death: bool,
    #[serde(default)]
    death_order: u64,
}

fn default_name() -> String {
    "Waypoint".into()
}

fn default_color() -> u32 {
    0xff40_c8ff
}

fn default_size() -> f32 {
    1.0
}

fn default_icon() -> String {
    "letter".into()
}

#[derive(Default, Serialize, Deserialize)]
struct SavedData {
    #[serde(default)]
    waypoints: Vec<Waypoint>,
    #[serde(default)]
    deleted: Vec<Waypoint>,
}

#[derive(Default)]
struct State {
    scope: Option<String>,
    current_dimension: String,
    view_dimension: String,
    path: Option<ConfigPath>,
    waypoints: Vec<Waypoint>,
    deleted: Vec<Waypoint>,
    next_id: u64,
    selected_id: Option<u64>,
    player_pos: Option<[f64; 3]>,
    status: String,
    screen: Option<WaypointScreen>,
    editor: Option<gui::Draft>,
    confirm_delete: Option<u64>,
    deaths: deaths::DeathTracker,
    animation: animation::WindowAnimation,
    gui_transform: animation::Transform,
    page: usize,
}

#[derive(Default)]
pub struct WaypointsMod {
    state: Mutex<State>,
}

impl WaypointsMod {
    fn scope(host: &dyn ClientHost) -> Option<String> {
        let server = host.client_session().client_server()?;
        if server.integrated_local {
            server.save_folder.map(|folder| format!("world:{folder}"))
        } else {
            server.address.map(|address| format!("server:{address}"))
        }
    }

    fn load_dimension(&self, host: &dyn ClientHost, state: &mut State, dimension: &str) {
        state.view_dimension = dimension.to_owned();
        state.screen = None;
        state.selected_id = None;
        state.editor = None;
        state.confirm_delete = None;
        state.page = 0;
        state.path = None;
        state.waypoints.clear();
        state.deleted.clear();
        state.status.clear();
        let Some(scope) = state.scope.as_deref() else {
            return;
        };
        // A stable key keeps world/server paths portable without using display names.
        let hash = scope.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
        let path = match ConfigPath::new(&format!(
            "worlds/{hash:016x}/{}.json",
            dimension.replace(':', "_")
        )) {
            Ok(path) => path,
            Err(error) => {
                state.status = error.to_string();
                return;
            }
        };
        let saved = match host.data_files().read(&path) {
            Ok(bytes) => match serde_json::from_slice::<SavedData>(&bytes) {
                Ok(saved) => saved,
                Err(error) => {
                    state.status = error.to_string();
                    return;
                }
            },
            Err(ConfigFileError::NotFound) => SavedData::default(),
            Err(error) => {
                state.status = error.to_string();
                return;
            }
        };
        state.waypoints = saved.waypoints;
        state.deleted = saved.deleted;
        state.deleted.truncate(MAX_UNDO);
        let mut next_id = 1;
        let mut seen = std::collections::BTreeSet::new();
        for point in state.waypoints.iter_mut().chain(&mut state.deleted) {
            if point.id == 0 || point.id == u64::MAX || !seen.insert(point.id) {
                while seen.contains(&next_id) {
                    next_id += 1;
                }
                point.id = next_id;
                seen.insert(point.id);
            }
            point.size = if point.size.is_finite() {
                point.size.clamp(0.25, 4.0)
            } else {
                default_size()
            };
        }
        state.next_id = seen.last().copied().unwrap_or(0) + 1;
        state.path = Some(path);
    }

    fn save(host: &dyn ClientHost, state: &mut State) {
        let Some(path) = state.path.as_ref() else {
            return;
        };
        let saved = SavedData {
            waypoints: state.waypoints.clone(),
            deleted: state.deleted.clone(),
        };
        let result = serde_json::to_vec_pretty(&saved)
            .map_err(|error| error.to_string())
            .and_then(|bytes| host.data_files().write(path, &bytes).map_err(|error| error.to_string()));
        if let Err(error) = result {
            state.status = error;
        }
    }

    fn apply(&self, host: &dyn ClientHost, action: Action) {
        let mut state = self.state.lock().unwrap();
        if state.animation.is_closing() { return; }
        if let Some(draft) = state.screen.as_ref().and_then(WaypointScreen::draft) {
            state.editor = Some(draft);
        }
        state.status.clear();
        if !matches!(&action, Action::Delete(_)) { state.confirm_delete = None; }
        let page_size = state.screen.as_ref().map_or(4, |screen| gui::page_size(screen.height));
        match action {
            Action::SelectDimension(dimension) => {
                self.load_dimension(host, &mut state, &dimension);
                return;
            }
            Action::SelectWaypoint(id) => {
                if let Some(point) = state.waypoints.iter().find(|point| point.id == id) {
                    state.editor = Some(gui::Draft::from_point(point, &state.view_dimension));
                    state.selected_id = Some(id);
                }
            }
            Action::New => {
                if state.path.is_none() || state.player_pos.is_none() { return; }
                let dimension = state.current_dimension.clone();
                if state.view_dimension != dimension {
                    self.load_dimension(host, &mut state, &dimension);
                }
                state.editor = Some(gui::Draft::new(host, &dimension, state.player_pos));
                state.selected_id = None;
            }
            Action::Cancel => {
                state.editor = None;
                state.selected_id = None;
            }
            Action::PreviousPage => state.page = state.page.saturating_sub(1),
            Action::NextPage => {
                let pages = state.waypoints.len().div_ceil(page_size).max(1);
                state.page = (state.page + 1).min(pages - 1);
            }
            Action::Close => {
                // Keep the current page alive until the closing frame has faded out.
                // Dropping focus also dismisses the native keyboard while it animates.
                state.animation.request_close(host.millis());
                if let Some(screen) = state.screen.as_mut() {
                    screen.widgets.set_focus(host, None);
                }
                return;
            }
            Action::Here => {
                let position = state.player_pos.filter(|p| p.iter().all(|v| v.is_finite()));
                let dimension = state.current_dimension.clone();
                if let (Some(draft), Some(position)) = (state.editor.as_mut(), position) {
                    draft.coords = position.map(|value| (value.floor() as i32).to_string());
                    draft.dimension = dimension;
                }
            }
            Action::CycleDimension => {
                if let Some(draft) = state.editor.as_mut() {
                    draft.dimension = match draft.dimension.as_str() {
                        OVERWORLD => NETHER, NETHER => THE_END, _ => OVERWORLD,
                    }.into();
                }
            }
            Action::Appearance => {
                if let Some(draft) = state.editor.as_mut() { draft.appearance = !draft.appearance; }
            }
            Action::Color(color) => {
                if let Some(draft) = state.editor.as_mut() { draft.color = format!("{:06X}", color & 0xffffff); }
            }
            Action::ToggleDraftHidden => {
                if let Some(draft) = state.editor.as_mut() { draft.hidden = !draft.hidden; }
            }
            Action::ToggleDraftArchived => {
                if let Some(draft) = state.editor.as_mut() { draft.archived = !draft.archived; }
            }
            Action::Save => {
                let Some(draft) = state.editor.clone() else { return };
                let Some(color) = parse_color(&draft.color) else {
                    state.status = gui::tr(host, "error_color"); return;
                };
                let Ok(size) = draft.size.trim().parse::<f32>() else {
                    state.status = gui::tr(host, "error_size"); return;
                };
                let coords: Option<Vec<i32>> = draft.coords.iter().map(|n| n.trim().parse().ok()).collect();
                let Some(coords) = coords else {
                    state.status = gui::tr(host, "error_coords"); return;
                };
                if !size.is_finite() || draft.name.trim().is_empty() {
                    state.status = gui::tr(host, "error_name_size"); return;
                }
                let icon = draft.icon.trim().to_ascii_lowercase();
                if !["letter", "diamond", "star", "flag", "cross", "circle"].contains(&icon.as_str()) {
                    state.status = gui::tr(host, "error_icon"); return;
                }
                let mut point = match draft.id {
                    Some(id) => match state.waypoints.iter().find(|p| p.id == id) {
                        Some(point) => point.clone(),
                        None => { state.status = gui::tr(host, "error_missing"); return; }
                    },
                    None => Waypoint {
                        id: state.next_id, name: String::new(), pos: [0; 3], color,
                        size, icon: icon.clone(), hidden: false, archived: false,
                        death: false, death_order: 0,
                    },
                };
                let name: String = draft.name.trim().chars().take(48).collect();
                if point.name != name || draft.dimension != state.view_dimension {
                    point.death = false;
                }
                point.name = name;
                point.pos = [coords[0], coords[1], coords[2]];
                point.color = color;
                point.size = size.clamp(0.25, 4.0);
                point.icon = icon;
                point.hidden = draft.hidden;
                point.archived = draft.archived;
                if draft.dimension != state.view_dimension {
                    // Copy to the target first; a failed write never drops the original.
                    let result = deaths::move_point(host, &mut state, &draft.dimension, point);
                    if let Err(error) = result { state.status = error; return; }
                    if let Some(id) = draft.id {
                        state.waypoints.retain(|p| p.id != id);
                        Self::save(host, &mut state);
                        if !state.status.is_empty() { return; }
                    }
                    self.load_dimension(host, &mut state, &draft.dimension);
                } else {
                    if draft.id.is_none() {
                        if state.waypoints.iter().filter(|p| !p.death).count() >= MAX_POINTS {
                            state.status = gui::tr(host, "error_limit"); return;
                        }
                        let Some(next) = state.next_id.checked_add(1).filter(|n| *n < u64::MAX) else { return };
                        state.next_id = next;
                        state.waypoints.push(point);
                    } else if let Some(stored) = state.waypoints.iter_mut().find(|p| Some(p.id) == draft.id) {
                        *stored = point;
                    }
                    Self::save(host, &mut state);
                    if !state.status.is_empty() { return; }
                }
                state.editor = None;
                state.selected_id = None;
            }
            Action::ToggleHidden(id) => {
                if let Some(point) = state.waypoints.iter_mut().find(|p| p.id == id) { point.hidden = !point.hidden; }
                Self::save(host, &mut state);
            }
            Action::Delete(id) => {
                if state.confirm_delete != Some(id) {
                    state.confirm_delete = Some(id);
                    state.screen = None;
                    return;
                }
                if let Some(index) = state.waypoints.iter().position(|p| p.id == id) {
                    let point = state.waypoints.remove(index);
                    state.deleted.push(point);
                    if state.deleted.len() > MAX_UNDO { state.deleted.remove(0); }
                    Self::save(host, &mut state);
                }
                state.confirm_delete = None;
            }
            Action::RestoreDeleted => {
                if state.waypoints.iter().filter(|p| !p.death).count() >= MAX_POINTS {
                    state.status = gui::tr(host, "error_limit"); return;
                }
                if let Some(point) = state.deleted.pop() {
                    state.waypoints.push(point);
                    state.page = (state.waypoints.len() - 1) / page_size;
                    Self::save(host, &mut state);
                }
            }
        }
        state.page = state.page.min(state.waypoints.len().div_ceil(page_size).max(1) - 1);
        state.screen = None;
    }

    fn input(&self, host: &dyn ClientHost, input: impl FnOnce(&mut Widgets) -> Outcome) -> Flow {
        if host.mod_screen() != Some(SCREEN_ID) { return Flow::Continue; }
        let (outcome, action) = {
            let mut state = self.state.lock().unwrap();
            if state.animation.is_closing() { return Flow::Cancel; }
            let Some(screen) = state.screen.as_mut() else { return Flow::Cancel };
            let outcome = input(&mut screen.widgets);
            let action = match outcome {
                Outcome::Pressed(id) => screen.action(id),
                Outcome::Submitted(_) => Some(Action::Save),
                _ => None,
            };
            (outcome, action)
        };
        if let Some(action) = action { self.apply(host, action); }
        if outcome.handled() { Flow::Cancel } else { Flow::Continue }
    }
}

fn parse_color(value: &str) -> Option<u32> {
    let digits = value.trim().trim_start_matches('#');
    if digits.len() != 6 {
        return None;
    }
    Some(0xff00_0000 | u32::from_str_radix(digits, 16).ok()?)
}


// Badge colours, contrast and compact labels adapted from Atlas (MIT).
// See NOTICE-Atlas.txt for attribution and the original licence.
fn fit_text(draw: &dyn DrawContext, text: &str, width: f32) -> String {
    if width <= 0.0 {
        return String::new();
    }
    if draw.text_width(text) <= width {
        return text.to_owned();
    }
    let mut fitted = text.to_owned();
    while !fitted.is_empty() {
        fitted.pop();
        let shortened = format!("{fitted}...");
        if draw.text_width(&shortened) <= width {
            return shortened;
        }
    }
    String::new()
}

fn scaled_text(draw: &mut dyn DrawContext, text: &str, at: [f32; 2], color: u32, scale: f32) {
    let _ = draw.gui_paint(&[
        GuiDraw::Push(vec![PoseOp::Translate(at[0], at[1]), PoseOp::Scale(scale, scale)]),
        GuiDraw::Text { text: Text::literal(text), x: 0, y: 0, color, shadow: false },
        GuiDraw::Pop,
    ]);
}

fn contrast_ink(color: u32) -> u32 {
    let r = (color >> 16) & 255;
    let g = (color >> 8) & 255;
    let b = color & 255;
    if r * 299 + g * 587 + b * 114 > 140_000 { 0x101010 } else { 0xffffff }
}

fn marker_half(size: f32) -> f32 {
    // GUI pixels, independent of distance: no perspective growth at 500/1000 m.
    let size = if size.is_finite() { size.clamp(0.25, 4.0) } else { 1.0 };
    4.5 * size
}

fn badge(draw: &mut dyn DrawContext, at: [f32; 2], point: &Waypoint, half: f32, hot: bool, alpha: u32) {
    let [x, y] = at;
    let rgb = if point.hidden || point.archived { 0x777777 } else { point.color & 0xffffff };
    let a = alpha.min(255) << 24;
    let ring = if hot { a | 0xffffff } else { (alpha.min(255) * 112 / 255) << 24 };
    draw.fill([x - half - 0.5, y - half - 0.5, half * 2.0 + 1.0, half * 2.0 + 1.0], ring);
    draw.fill([x - half, y - half, half * 2.0, half * 2.0], a | rgb);
    if half < 3.0 {
        return;
    }
    let ink = a | contrast_ink(rgb);
    let radius = half * 0.67;
    let vertex = |v: [f32; 2]| [x + v[0] * radius, y + v[1] * radius];
    match point.icon.as_str() {
        "diamond" => draw.quad([
            vertex([0.0, -1.0]), vertex([1.0, 0.0]),
            vertex([0.0, 1.0]), vertex([-1.0, 0.0]),
        ], ink),
        "cross" => {
            draw.fill([x - radius, y - radius * 0.25, radius * 2.0, radius * 0.5], ink);
            draw.fill([x - radius * 0.25, y - radius, radius * 0.5, radius * 2.0], ink);
        }
        "flag" => {
            draw.fill([x - radius * 0.6, y - radius, (radius * 0.25).max(0.5), radius * 2.0], ink);
            draw.quad([
                vertex([-0.5, -1.0]), vertex([1.0, -0.45]),
                vertex([-0.5, 0.2]), vertex([-0.5, -1.0]),
            ], ink);
        }
        "star" | "circle" => {
            let count = if point.icon == "star" { 10 } else { 16 };
            let corner = |i: usize| {
                let angle = i as f32 * std::f32::consts::TAU / count as f32
                    - std::f32::consts::FRAC_PI_2;
                let length = if point.icon == "star" && i % 2 == 1 { 0.42 } else { 1.0 };
                vertex([angle.cos() * length, angle.sin() * length])
            };
            for i in 0..count {
                draw.quad([at, corner(i), corner((i + 1) % count), at], ink);
            }
        }
        _ => {
            let letter = point.name.chars().next().unwrap_or('?').to_uppercase().to_string();
            let scale = half / 5.0;
            let width = draw.text_width(&letter) * scale;
            scaled_text(draw, &letter, [x - width * 0.5, y - 3.5 * scale], ink, scale);
        }
    }
}

fn distance_text(distance: f64) -> String {
    if distance >= 1000.0 {
        format!("{:.1} km", distance / 1000.0)
    } else {
        format!("{distance:.0} m")
    }
}

fn marker_label(draw: &mut dyn DrawContext, text: &str, x: f32, top: f32, viewport: f32) {
    const SCALE: f32 = 0.75;
    let text = fit_text(draw, text, ((viewport - 8.0).max(0.0) / SCALE).min(160.0));
    let width = draw.text_width(&text) * SCALE;
    let left = (x - width * 0.5).clamp(2.0, (viewport - width - 2.0).max(2.0));
    draw.fill([left - 2.0, top - 1.0, width + 4.0, 8.0], 0x5000_0000);
    scaled_text(draw, &text, [left, top], 0xf0ff_ffff, SCALE);
}


#[mod_api::horizon_mod]
impl Hooks for WaypointsMod {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        registrar.register_key_mapping(
            KeyRegistration::new(OPEN_KEY, "key.keyboard.y")
                .label("key.horizon_waypoints.open")
                .category("key.categories.horizon_waypoints"),
        );
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        let now = host.millis();
        let close_ready = self.state.lock().unwrap().animation.close_ready(now);
        if close_ready && host.mod_screen() == Some(MOD_ID) {
            host.mod_screen_close(MOD_ID);
        }
        if host.mod_screen() != Some(MOD_ID) {
            // A death screen, disconnect or another screen may interrupt the animation.
            // Never keep a stale close request that could affect the next opening.
            let mut state = self.state.lock().unwrap();
            state.animation.reset();
            state.gui_transform = animation::Transform::default();
            state.screen = None;
            state.editor = None;
            state.selected_id = None;
            state.confirm_delete = None;
        }
        // playing() is false on the death screen and in mod GUIs. Observe the
        // connected player's health there too, including immediate respawns.
        let Some(scope) = Self::scope(host) else {
            if host.mod_screen() == Some(MOD_ID) { host.mod_screen_close(MOD_ID); }
            *self.state.lock().unwrap() = State::default();
            return;
        };
        let dimension = host.dimension().to_owned();
        {
            let mut state = self.state.lock().unwrap();
            let changed_scope = state.scope.as_deref() != Some(scope.as_str());
            if changed_scope { *state = State::default(); }
            if changed_scope || state.current_dimension != dimension
                || (host.mod_screen() != Some(MOD_ID) && state.view_dimension != dimension)
            {
                state.scope = Some(scope);
                state.current_dimension = dimension.clone();
                self.load_dimension(host, &mut state, &dimension);
            }
            state.player_pos = host.local_player().and_then(|player| player.entity().position(host));
            deaths::tick(host, &mut state);
        }
        if host.playing() && host.mod_screen().is_none() && host.consume_click(MOD_ID, OPEN_KEY)
            && host.mod_screen_open(MOD_ID)
        {
            self.state.lock().unwrap().animation.open(now);
        }
    }

    fn client_level_unload(&self, _: &mut dyn ClientHost, _: &mut mod_api::ClientLevelUnloadEvent<'_>) {
        // Respawn/dimension transfer also unloads a level. Keep the death
        // observation until the next tick can reconcile its server location.
        let mut state = self.state.lock().unwrap();
        state.screen = None;
        state.player_pos = None;
        state.animation.reset();
        state.gui_transform = animation::Transform::default();
    }

    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
        if event.gui_hidden || !event.focused || !host.playing() {
            return;
        }
        let (points, player) = {
            let state = self.state.lock().unwrap();
            if state.view_dimension != state.current_dimension
                || host.dimension() != state.current_dimension.as_str()
            {
                return;
            }
            let Some(player) = state.player_pos else { return };
            (state.waypoints.clone(), player)
        };
        let [width, height] = event.batch.size();
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return;
        }
        let mut visible = Vec::new();
        for point in points.iter().filter(|point| !point.hidden && !point.archived) {
            let center = [
                f64::from(point.pos[0]) + 0.5,
                f64::from(point.pos[1]) + 0.5,
                f64::from(point.pos[2]) + 0.5,
            ];
            // Use this Horizon revision's projection, including its camera/FOV conventions.
            let Some([nx, ny, _]) = host.project(center) else { continue };
            if !nx.is_finite() || !ny.is_finite() || nx.abs() > 1.0 || ny.abs() > 1.0 {
                continue;
            }
            let distance = ((center[0] - player[0]).powi(2)
                + (center[1] - player[1]).powi(2)
                + (center[2] - player[2]).powi(2)).sqrt();
            if distance.is_finite() {
                visible.push((distance, nx, ny, point));
            }
        }
        // Near markers stay legible on top of distant ones, as in Atlas.
        visible.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (distance, nx, ny, point) in visible {
            let at = [(nx + 1.0) * 0.5 * width, (1.0 - ny) * 0.5 * height];
            let half = marker_half(point.size);
            let looking = nx.abs() <= 0.12 && ny.abs() <= 0.16;
            badge(event.batch, at, point, half, looking, 208);
            let top = at[1] + half + 2.0;
            marker_label(event.batch, &point.name, at[0], top, width);
            if looking {
                marker_label(event.batch, &distance_text(distance), at[0], top + 8.5, width);
            }
        }
    }


    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if host.mod_screen() != Some(MOD_ID) { return; }
        let [width, height] = event.draw.size();
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 { return; }
        let viewport = [width, height];
        let scale = (width / 240.0).min(height / 180.0).min(1.0);
        let (width, height) = (width / scale, height / scale);
        let mut state = self.state.lock().unwrap();
        state.animation.ensure_open(host.millis());
        let frame = state.animation.frame(host.millis());
        let transform = animation::Transform::window(scale, viewport, frame);
        state.gui_transform = transform;
        let page_size = gui::page_size(height);
        state.page = state.page.min(state.waypoints.len().div_ceil(page_size).max(1) - 1);
        if state.screen.as_ref().is_none_or(|screen| {
            screen.dimension != state.view_dimension || screen.width != width || screen.height != height
        }) {
            if let Some(draft) = state.screen.as_ref().and_then(WaypointScreen::draft) {
                state.editor = Some(draft);
            }
            state.screen = Some(WaypointScreen::new(
                host, width, height, &state.view_dimension, &state.waypoints, &state.deleted,
                state.editor.clone(), state.page, state.confirm_delete, state.player_pos,
            ));
        }
        let status = state.status.clone();
        let closing = state.animation.is_closing();
        // The backdrop fades independently of the panel's centre-based zoom.
        event.draw.fill(
            [0.0, 0.0, viewport[0], viewport[1]],
            animation::fade(0x8c00_0000, frame.alpha),
        );
        if let Some(screen) = state.screen.as_mut() {
            let mouse = if closing {
                screen.widgets.set_focus(host, None);
                [-1.0e6, -1.0e6]
            } else {
                transform.inverse(event.screen.mouse)
            };
            let mut draw = gui::ScaledDraw { draw: event.draw, transform };
            screen.draw(&mut draw, host, mouse, &status);
        }
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        let at = self.state.lock().unwrap().gui_transform.inverse(event.screen.mouse);
        self.input(host, |widgets| widgets.mouse_pressed(host, at, event.button, event.modifiers))
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        self.input(host, |widgets| widgets.mouse_released(event.button))
    }

    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        let at = self.state.lock().unwrap().gui_transform.inverse(event.screen.mouse);
        self.input(host, |widgets| widgets.mouse_dragged(host, at, event.button))
    }

    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        if host.mod_screen() == Some(MOD_ID) && event.key == "key.keyboard.escape" {
            let state = self.state.lock().unwrap();
            if state.animation.is_closing() { return Flow::Cancel; }
            let editing = state.editor.is_some();
            drop(state);
            self.apply(host, if editing { Action::Cancel } else { Action::Close });
            return Flow::Cancel;
        }
        self.input(host, |widgets| widgets.key_pressed(host, event.key, event.modifiers))
    }

    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        self.input(host, |widgets| widgets.char_typed(host, event.c))
    }
}
