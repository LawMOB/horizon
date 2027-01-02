//! Чат-команды мода: `/rustematica ...`.
//!
//! Команды обрабатываются на клиенте в хуке `command` (до отправки на сервер)
//! и зарегистрированы в `register_client_commands` для подсказок и подсветки.

use mod_api::ClientHost;
use uuid::Uuid;

use crate::compare::scan::HostWorldProvider;
use crate::material_list::MaterialList;
use crate::placement::placement::{ComparisonMode, LayerMode, PlacementMode, RenderStyle};
use crate::schematic::capture::{capture_region, save_with_backup, CaptureOptions};
use crate::schematic::transform::{LocalBlockPos, Mirror, Rotation};
use crate::state::ModState;

/// Корневое имя команды.
pub const ROOT: &str = "rustematica";

/// Короткий алиас команды.
pub const SHORT_ROOT: &str = "rtm";

/// Зарегистрированные использования для дерева клиентских команд (подсказки в чате).
pub const CLIENT_USAGES: &[&str] = &[
    "rustematica",
    "rustematica help",
    "rustematica status",
    "rustematica list",
    "rustematica placements",
    "rustematica schemas",
    "rustematica reload",
    "rustematica select <index:integer>",
    "rustematica next",
    "rustematica add [schema:word]",
    "rustematica addat <x:integer> <y:integer> <z:integer>",
    "rustematica remove [index:integer]",
    "rustematica clear",
    "rustematica pos",
    "rustematica pos here",
    "rustematica pos <x:integer> <y:integer> <z:integer>",
    "rustematica move",
    "rustematica move here",
    "rustematica move <x:integer> <y:integer> <z:integer>",
    "rustematica rotate",
    "rustematica rotate <mode:word>",
    "rustematica mirror",
    "rustematica mirror <mode:word>",
    "rustematica layer",
    "rustematica layer <mode:word>",
    "rustematica layer <mode:word> <a:integer>",
    "rustematica layer <mode:word> <a:integer> <b:integer>",
    "rustematica opacity <value:integer>",
    "rustematica style",
    "rustematica style <style:word>",
    "rustematica compare",
    "rustematica compare <mode:word>",
    "rustematica verify",
    "rustematica mode",
    "rustematica mode <mode:word>",
    "rustematica bind",
    "rustematica bind <state:word>",
    "rustematica shift <axis:word> <delta:integer>",
    "rustematica offset <axis:word> <delta:integer>",
    "rustematica visible",
    "rustematica visible <state:word>",
    "rustematica easyplace",
    "rustematica easyplace <state:word>",
    "rustematica settings",
    "rustematica set <key:word> <value:word>",
    "rustematica materials",
    "rustematica materials <limit:integer>",
    "rustematica save",
    "rustematica gui",
    "rustematica select-schema <name:word>",
    "rustematica sel1",
    "rustematica sel1 <x:integer> <y:integer> <z:integer>",
    "rustematica sel2",
    "rustematica sel2 <x:integer> <y:integer> <z:integer>",
    "rustematica clear-sel",
    "rustematica save-schema <name:word>",
    "rustematica save-schema <name:word> confirm",
];

/// Разобрать строку команды: вернуть аргументы после корня, если это наша команда.
pub fn extract_args(line: &str) -> Option<Vec<String>> {
    let trimmed = line.trim();
    let trimmed = trimmed.strip_prefix('/').unwrap_or(trimmed);
    let mut parts = trimmed.split_whitespace();
    let root = parts.next()?.to_ascii_lowercase();
    if root != ROOT && root != SHORT_ROOT {
        return None;
    }
    Some(parts.map(|s| s.to_string()).collect())
}

fn say(host: &mut dyn ClientHost, state: &mut ModState, text: impl Into<String>) {
    let text = text.into();
    let _ = host.chat_line(mod_api::Text::literal(text.clone()));
    state.status_message = Some(text);
}

fn parse_bool(word: &str) -> Option<bool> {
    match word.to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" | "1" | "enable" | "show" => Some(true),
        "off" | "false" | "no" | "0" | "disable" | "hide" => Some(false),
        _ => None,
    }
}

fn parse_coord(token: &str, relative_base: i32) -> Result<i32, String> {
    let token = token.trim();
    if token == "~" {
        return Ok(relative_base);
    }
    if let Some(offset) = token.strip_prefix('~') {
        let value: i32 = offset
            .parse()
            .map_err(|_| format!("Invalid coordinate '{}'", token))?;
        return Ok(relative_base.saturating_add(value));
    }
    let value: i32 = token
        .parse()
        .map_err(|_| format!("Invalid coordinate '{}'", token))?;
    Ok(value)
}

fn parse_coords(tokens: &[&str], relative_to: LocalBlockPos) -> Result<LocalBlockPos, String> {
    if tokens.len() != 3 {
        return Err("Expected 3 coordinates: <x> <y> <z>".into());
    }
    Ok(LocalBlockPos::new(
        parse_coord(tokens[0], relative_to.x)?,
        parse_coord(tokens[1], relative_to.y)?,
        parse_coord(tokens[2], relative_to.z)?,
    ))
}

fn resolve_placement(state: &ModState, token: &str) -> Option<Uuid> {
    let ids = state.placement_ids();
    if let Ok(index) = token.parse::<usize>() {
        if index >= 1 && index <= ids.len() {
            return Some(ids[index - 1]);
        }
        return None;
    }
    let prefix = token.to_ascii_lowercase();
    ids.into_iter()
        .find(|id| id.to_string().starts_with(&prefix))
}

fn layer_to_string(mode: &LayerMode) -> String {
    match mode {
        LayerMode::All => "all".into(),
        LayerMode::Single { layer } => format!("single {}", layer),
        LayerMode::Range { min_layer, max_layer } => format!("range {}..{}", min_layer, max_layer),
        LayerMode::AllAbove { min_layer } => format!("above {}", min_layer),
        LayerMode::AllBelow { max_layer } => format!("below {}", max_layer),
        LayerMode::PlayerLayer => "player".into(),
    }
}

fn style_to_string(style: &RenderStyle) -> &'static str {
    style.as_str()
}

fn compare_to_string(mode: &ComparisonMode) -> &'static str {
    mode.as_str()
}

fn mirror_to_string(mirror: Mirror) -> &'static str {
    mirror.as_str()
}

fn rotation_to_string(rotation: Rotation) -> String {
    format!("{}", rotation.degrees())
}

fn help_lines() -> Vec<&'static str> {
    vec![
        "rustematica help | status | list [placements] | schemas | reload | save | gui",
        "rustematica add [schema] [x y z] | addat x y z | select <n|id> | next | remove [n] | clear",
        "rustematica pos|move [here|x y z] | rotate [cw|ccw|0|90|180|270] | mirror [none|x|z|xz]",
        "rustematica layer [all|single n|range a b|above n|below n|player|up|down] | opacity <0-255>",
        "rustematica mode [free|crosshair] | bind [on|off] | shift <x|y|z> <delta>",
        "rustematica style [all|missing|wrong|outline|origin] | compare [off|on|highlight] | verify",
        "rustematica visible [on|off] | easyplace [on|off] | settings | set <key> <value>",
        "rustematica materials [limit] | select-schema <name> | sel1 [x y z] | sel2 [x y z] | clear-sel",
        "rustematica save-schema <name> [confirm] | set author|description|unloaded|air <value>",
    ]
}

fn reply_help(host: &mut dyn ClientHost, state: &mut ModState) {
    for line in help_lines() {
        let _ = host.chat_line(mod_api::Text::literal(line));
    }
    state.status_message = Some("Chat commands: /rustematica help (alias /rtm)".into());
}

fn player_origin_or_error(
    host: &dyn ClientHost,
) -> Result<LocalBlockPos, String> {
    crate::player_origin(host).ok_or_else(|| "Player position is unavailable".to_string())
}

fn reply_placement_list(host: &mut dyn ClientHost, state: &mut ModState, title: &str) {
    let ids = state.placement_ids();
    if ids.is_empty() {
        say(host, state, format!("{}: no placements", title));
        return;
    }
    say(host, state, format!("{} ({}):", title, ids.len()));
    let limit = 50usize;
    for (i, id) in ids.iter().take(limit).enumerate() {
        let Some(pl) = state.placement_clone(*id) else {
            continue;
        };
        let schema = state.schema_key_of(&pl.schematic);
        let mark = if state.current_placement == Some(*id) {
            "*"
        } else {
            " "
        };
        let line = format!(
            "{}{}: {} {} origin=({},{},{}) rot={} mirror={} layer={} style={} cmp={} op={} {}",
            mark,
            i + 1,
            crate::short_uuid(id),
            schema,
            pl.origin.x,
            pl.origin.y,
            pl.origin.z,
            rotation_to_string(pl.rotation),
            mirror_to_string(pl.mirror),
            layer_to_string(&pl.layer_mode),
            style_to_string(&pl.render_style),
            compare_to_string(&pl.comparison_mode),
            pl.opacity,
            if pl.dimension != state.dimension {
                format!("dim={}", pl.dimension)
            } else {
                String::new()
            }
        );
        let _ = host.chat_line(mod_api::Text::literal(line));
    }
    if ids.len() > limit {
        let _ = host.chat_line(mod_api::Text::literal(format!(
            "... and {} more",
            ids.len() - limit
        )));
    }
    state.status_message = Some(format!("{}: {} placement(s)", title, ids.len()));
}

fn reply_schemas(host: &mut dyn ClientHost, state: &mut ModState) {
    if state.schemas.is_empty() {
        let dir = state.storage.schemas_dir().display().to_string();
        say(
            host,
            state,
            format!("No schemas loaded. Put .litematic/.schem files into {dir}; they are picked up automatically (~2s), or run /rustematica reload"),
        );
        return;
    }
    let mut keys: Vec<String> = state.schemas.keys().cloned().collect();
    keys.sort();
    let selected = state.selected_schema.clone();
    say(host, state, format!("Schemas ({}):", keys.len()));
    for (i, key) in keys.iter().enumerate() {
        let schema = &state.schemas[key];
        let (sx, sy, sz) = schema.size().unwrap_or((0, 0, 0));
        let mark = if selected.as_deref() == Some(key.as_str()) {
            "*"
        } else {
            " "
        };
        let _ = host.chat_line(mod_api::Text::literal(format!(
            "{}{}: {} [{}x{}x{}] blocks={}",
            mark,
            i + 1,
            key,
            sx,
            sy,
            sz,
            schema.total_block_count()
        )));
    }
    state.status_message = Some(format!("Schemas: {}", keys.len()));
}

fn reply_status(host: &mut dyn ClientHost, state: &mut ModState) {
    say(
        host,
        state,
        format!(
            "Rustematica: schemas={} placements={} selected_schema={} easyplace={} dim={}",
            state.schemas.len(),
            state.placements.len(),
            state.selected_schema.as_deref().unwrap_or("none"),
            if state.easy_place.active { "on" } else { "off" },
            crate::short_dim(&state.dimension)
        ),
    );
    if let Some(pl) = state.current_placement_clone() {
        let schema = state.schema_key_of(&pl.schematic);
        let _ = host.chat_line(mod_api::Text::literal(format!(
            "Current {} schema={} origin=({},{},{}) rot={} mirror={} layer={} opacity={} style={} compare={} visible={}",
            crate::short_uuid(&pl.id),
            schema,
            pl.origin.x,
            pl.origin.y,
            pl.origin.z,
            rotation_to_string(pl.rotation),
            mirror_to_string(pl.mirror),
            layer_to_string(&pl.layer_mode),
            pl.opacity,
            style_to_string(&pl.render_style),
            compare_to_string(&pl.comparison_mode),
            pl.visible
        )));
        if let Some(cache) = state.comparisons.get(&pl.id) {
            let _ = host.chat_line(mod_api::Text::literal(format!(
                "Verify cache: {}",
                crate::report_summary(&cache.report)
            )));
        }
    } else {
        let _ = host.chat_line(mod_api::Text::literal("No active placement"));
    }
    state.status_message = Some("Status printed".into());
}

fn reply_materials(host: &mut dyn ClientHost, state: &mut ModState, args: &[String]) {
    let limit = args
        .first()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(12)
        .clamp(1, 50);
    let (label, list) = if let Some(pl) = state.current_placement_clone() {
        let schema = state.schema_key_of(&pl.schematic);
        (
            format!("placement {} ({})", crate::short_uuid(&pl.id), schema),
            MaterialList::from_placement(&pl),
        )
    } else if let Some(key) = state.selected_schema.clone() {
        if let Some(schema) = state.schemas.get(&key) {
            (format!("schema {}", key), MaterialList::from_schematic(schema))
        } else {
            say(host, state, "No active placement or selected schema");
            return;
        }
    } else {
        say(host, state, "No active placement or selected schema");
        return;
    };
    say(
        host,
        state,
        format!(
            "Materials for {}: {} blocks, {} types",
            label,
            list.total_blocks(),
            list.unique_count()
        ),
    );
    for entry in list.iter().take(limit) {
        let _ = host.chat_line(mod_api::Text::literal(format!(
            "- {} x{}",
            entry.block_id, entry.total
        )));
    }
    if list.unique_count() > limit {
        let _ = host.chat_line(mod_api::Text::literal(format!(
            "... and {} more types (use /rustematica materials {})",
            list.unique_count() - limit,
            list.unique_count()
        )));
    }
    state.status_message = Some(format!("Materials: {} types", list.unique_count()));
}

fn reply_settings(host: &mut dyn ClientHost, state: &mut ModState) {
    let c = state.config.get();
    say(
        host,
        state,
        format!(
            "Settings: ghost_opacity={} easy_place_throttle={} show_region_outline={} show_block_outline={} show_origin_marker={} enabled={}",
            c.ghost_opacity,
            c.easy_place_throttle,
            c.show_region_outline,
            c.show_block_outline,
            c.show_origin_marker,
            c.enabled
        ),
    );
}

/// Применить команду к состоянию. Возвращает `true`, если команда распознана и выполнена.
pub fn execute(host: &mut dyn ClientHost, state: &mut ModState, args: &[String]) -> bool {
    let Some(sub) = args.first() else {
        reply_help(host, state);
        return true;
    };
    let sub = sub.to_ascii_lowercase();
    let rest = &args[1..];
    match sub.as_str() {
        "help" | "?" => reply_help(host, state),
        "status" => reply_status(host, state),
        "list" | "placements" => reply_placement_list(host, state, "Placements"),
        "schemas" => reply_schemas(host, state),
        "reload" => {
            let summary = crate::load_all_schemas_with_host(host, state);
            let count = state.schemas.len();
            let dir = state.storage.schemas_dir().display().to_string();
            let detail = summary
                .status_line()
                .map(|line| format!(" ({line})"))
                .unwrap_or_default();
            say(
                host,
                state,
                format!("Reloaded {} schema(s) from {}{}", count, dir, detail),
            );
        }
        "select-schema" | "schema" => {
            let Some(name) = rest.first() else {
                say(host, state, "Usage: /rustematica select-schema <name>");
                return true;
            };
            if state.select_schema(name) {
                let _ = state.save_persistent_state();
                say(
                    host,
                    state,
                    format!("Selected schema: {}", state.selected_schema.as_deref().unwrap_or(name)),
                );
            } else {
                say(host, state, format!("Schema not found: {}", name));
            }
        }
        "add" | "place" => {
            let player_pos = match player_origin_or_error(host) {
                Ok(p) => p,
                Err(e) => {
                    say(host, state, e);
                    return true;
                }
            };
            let (schema_key, origin) = match rest.len() {
                0 => (state.selected_schema.clone(), player_pos),
                1 => {
                    let schema = rest[0].clone();
                    (Some(schema), player_pos)
                }
                3 => {
                    // /rustematica add x y z (выбранная схема)
                    match parse_coords(&rest.iter().map(String::as_str).collect::<Vec<_>>(), player_pos) {
                        Ok(pos) => (state.selected_schema.clone(), pos),
                        Err(e) => {
                            say(host, state, e);
                            return true;
                        }
                    }
                }
                _ => {
                    let schema = rest[0].clone();
                    match parse_coords(&rest[1..4].iter().map(String::as_str).collect::<Vec<_>>(), player_pos) {
                        Ok(pos) => (Some(schema), pos),
                        Err(e) => {
                            say(host, state, e);
                            return true;
                        }
                    }
                }
            };
            let Some(schema_key) = schema_key else {
                say(host, state, "No schema selected. Use /rustematica select-schema <name> or /rustematica add <schema>");
                return true;
            };
            let Some(key) = state.find_schema_key(&schema_key) else {
                say(host, state, format!("Schema not found: {}", schema_key));
                return true;
            };
            state.selected_schema = Some(key.clone());
            if let Some(id) = state.add_placement(&key, origin) {
                state.current_placement = Some(id);
                crate::scroll_placement_into_view(state);
                let _ = state.save_persistent_state();
                say(
                    host,
                    state,
                    format!(
                        "Added placement {} ({}) at {}, {}, {}",
                        crate::short_uuid(&id),
                        key,
                        origin.x,
                        origin.y,
                        origin.z
                    ),
                );
            } else {
                say(host, state, format!("Failed to add placement ({})", key));
            }
        }
        "addat" => {
            let player_pos = match player_origin_or_error(host) {
                Ok(p) => p,
                Err(e) => {
                    say(host, state, e);
                    return true;
                }
            };
            if rest.len() != 3 {
                say(host, state, "Usage: /rustematica addat <x> <y> <z>");
                return true;
            }
            let origin = match parse_coords(&rest.iter().map(String::as_str).collect::<Vec<_>>(), player_pos) {
                Ok(p) => p,
                Err(e) => {
                    say(host, state, e);
                    return true;
                }
            };
            let Some(key) = state.selected_schema.clone() else {
                say(host, state, "No schema selected. Use /rustematica select-schema <name>");
                return true;
            };
            if let Some(id) = state.add_placement(&key, origin) {
                state.current_placement = Some(id);
                crate::scroll_placement_into_view(state);
                let _ = state.save_persistent_state();
                say(
                    host,
                    state,
                    format!(
                        "Added placement {} ({}) at {}, {}, {}",
                        crate::short_uuid(&id),
                        key,
                        origin.x,
                        origin.y,
                        origin.z
                    ),
                );
            } else {
                say(host, state, format!("Failed to add placement ({})", key));
            }
        }
        "select" | "sel" => {
            let Some(token) = rest.first() else {
                say(host, state, "Usage: /rustematica select <index|id-prefix>");
                return true;
            };
            if let Some(id) = resolve_placement(state, token) {
                state.current_placement = Some(id);
                crate::scroll_placement_into_view(state);
                let _ = state.save_persistent_state();
                say(host, state, format!("Selected placement {}", crate::short_uuid(&id)));
            } else {
                say(host, state, format!("Placement not found: {}", token));
            }
        }
        "next" => {
            if let Some(id) = state.select_next_placement() {
                crate::scroll_placement_into_view(state);
                let _ = state.save_persistent_state();
                say(host, state, format!("Selected placement {}", crate::short_uuid(&id)));
            } else {
                say(host, state, "No placements");
            }
        }
        "remove" | "del" | "delete" => {
            let target = if let Some(token) = rest.first() {
                resolve_placement(state, token)
            } else {
                state.current_placement
            };
            match target {
                Some(id) if state.remove_placement(id) => {
                    let _ = state.save_persistent_state();
                    say(host, state, format!("Removed placement {}", crate::short_uuid(&id)));
                }
                Some(_) => say(host, state, "Failed to remove placement"),
                None => say(host, state, "Placement not found"),
            }
        }
        "clear" => {
            let count = state.placements.len();
            state.clear_placements();
            let _ = state.save_persistent_state();
            say(host, state, format!("Cleared {} placement(s)", count));
        }
        "pos" | "move" => {
            let player_pos = match player_origin_or_error(host) {
                Ok(p) => p,
                Err(e) => {
                    say(host, state, e);
                    return true;
                }
            };
            let pos = if rest.is_empty() || rest[0].eq_ignore_ascii_case("here") {
                player_pos
            } else {
                match parse_coords(&rest.iter().map(String::as_str).collect::<Vec<_>>(), player_pos) {
                    Ok(p) => p,
                    Err(e) => {
                        say(host, state, e);
                        return true;
                    }
                }
            };
            if let Some(id) = crate::with_current_placement(state, |p| p.origin = pos) {
                state.invalidate_comparison(id);
                let _ = state.save_persistent_state();
                say(
                    host,
                    state,
                    format!(
                        "Moved {} to {}, {}, {}",
                        crate::short_uuid(&id),
                        pos.x,
                        pos.y,
                        pos.z
                    ),
                );
            } else {
                say(host, state, "No active placement");
            }
        }
        "rotate" => {
            let mode = rest.first().map(|s| s.to_ascii_lowercase());
            let result = crate::with_current_placement(state, |p| match mode.as_deref() {
                None | Some("cw") | Some("cw90") => p.rotate_cw(),
                Some("ccw") => p.rotate_ccw(),
                Some("180") => p.rotation = Rotation::R180,
                Some("270") => p.rotation = Rotation::R270,
                Some("90") => p.rotation = Rotation::R90,
                Some("0") => p.rotation = Rotation::R0,
                Some("180cw") => p.rotation = Rotation::R180,
                _ => p.rotate_cw(),
            });
            let valid = match mode.as_deref() {
                None | Some("cw") | Some("ccw") | Some("0") | Some("90") | Some("180")
                | Some("270") | Some("cw90") | Some("180cw") => true,
                _ => false,
            };
            if !valid {
                say(host, state, "Usage: /rustematica rotate [cw|ccw|0|90|180|270]");
                return true;
            }
            match result {
                Some(id) => {
                    state.invalidate_comparison(id);
                    let _ = state.save_persistent_state();
                    let rot = state
                        .placement_clone(id)
                        .map(|p| p.rotation.degrees())
                        .unwrap_or(0);
                    say(host, state, format!("Rotated {} to {} deg", crate::short_uuid(&id), rot));
                }
                None => say(host, state, "No active placement"),
            }
        }
        "mirror" => {
            let requested = rest.first().map(|s| s.to_ascii_lowercase());
            let parsed = match requested.as_deref() {
                None | Some("cycle") => None,
                Some(mode) => match Mirror::parse(mode) {
                    Some(m) => Some(m),
                    None => {
                        say(host, state, "Usage: /rustematica mirror [none|x|z|xz]");
                        return true;
                    }
                },
            };
            let result = crate::with_current_placement(state, |p| match parsed {
                Some(m) => p.mirror = m,
                None => p.toggle_mirror(),
            });
            match result {
                Some(id) => {
                    state.invalidate_comparison(id);
                    let _ = state.save_persistent_state();
                    let mirror = state
                        .placement_clone(id)
                        .map(|p| mirror_to_string(p.mirror).to_string())
                        .unwrap_or_default();
                    say(host, state, format!("Mirror {}: {}", crate::short_uuid(&id), mirror));
                }
                None => say(host, state, "No active placement"),
            }
        }
        "layer" => {
            let Some(mode_word) = rest.first().map(|s| s.to_ascii_lowercase()) else {
                match state.current_placement_clone() {
                    Some(p) => say(host, state, format!("Current layer mode: {}", layer_to_string(&p.layer_mode))),
                    None => say(host, state, "No active placement"),
                }
                return true;
            };
            let max = state
                .current_placement_clone()
                .map(|p| crate::placement_max_layer(&p))
                .unwrap_or(0);
            let current = state.current_placement;
            let Some(id) = current else {
                say(host, state, "No active placement");
                return true;
            };
            let parse_layer = |idx: usize| -> Option<i32> {
                rest.get(idx).and_then(|s| s.parse::<i32>().ok())
            };
            let new_mode: LayerMode = match mode_word.as_str() {
                "up" => {
                    crate::with_current_placement(state, |p| crate::step_placement_layer(p, 1));
                    state.invalidate_comparison(id);
                    let _ = state.save_persistent_state();
                    let layer = state
                        .current_placement_clone()
                        .map(|p| match p.layer_mode {
                            LayerMode::Single { layer } => layer,
                            _ => 0,
                        })
                        .unwrap_or(0);
                    say(host, state, format!("Layer: {}", layer));
                    return true;
                }
                "down" => {
                    crate::with_current_placement(state, |p| crate::step_placement_layer(p, -1));
                    state.invalidate_comparison(id);
                    let _ = state.save_persistent_state();
                    let layer = state
                        .current_placement_clone()
                        .map(|p| match p.layer_mode {
                            LayerMode::Single { layer } => layer,
                            _ => 0,
                        })
                        .unwrap_or(0);
                    say(host, state, format!("Layer: {}", layer));
                    return true;
                }
                "all" => LayerMode::All,
                "player" => LayerMode::PlayerLayer,
                "here" => {
                    let Some(py) = crate::player_world_y(host) else {
                        say(host, state, "Player position is unavailable");
                        return true;
                    };
                    let layer = state
                        .current_placement_clone()
                        .map(|p| p.layer_of_world_y(py).clamp(0, crate::placement_max_layer(&p)))
                        .unwrap_or(0);
                    LayerMode::Single { layer }
                }
                "single" | "s" => match parse_layer(1) {
                    Some(layer) => LayerMode::Single { layer },
                    None => {
                        say(host, state, "Usage: /rustematica layer single <n>");
                        return true;
                    }
                },
                "range" | "r" => match (parse_layer(1), parse_layer(2)) {
                    (Some(a), Some(b)) => LayerMode::Range {
                        min_layer: a,
                        max_layer: b,
                    },
                    _ => {
                        say(host, state, "Usage: /rustematica layer range <min> <max>");
                        return true;
                    }
                },
                "above" | "a" => match parse_layer(1) {
                    Some(min_layer) => LayerMode::AllAbove { min_layer },
                    None => {
                        say(host, state, "Usage: /rustematica layer above <n>");
                        return true;
                    }
                },
                "below" | "b" => match parse_layer(1) {
                    Some(max_layer) => LayerMode::AllBelow { max_layer },
                    None => {
                        say(host, state, "Usage: /rustematica layer below <n>");
                        return true;
                    }
                },
                other => match other.parse::<i32>() {
                    Ok(layer) => LayerMode::Single { layer },
                    Err(_) => {
                        say(
                            host,
                            state,
                            "Usage: /rustematica layer [all|single n|range a b|above n|below n|player|up|down]",
                        );
                        return true;
                    }
                },
            };
            let normalized = crate::normalize_layer_mode(new_mode, max);
            crate::with_current_placement(state, |p| p.layer_mode = normalized.clone());
            state.invalidate_comparison(id);
            let _ = state.save_persistent_state();
            say(host, state, format!("Layer mode: {}", layer_to_string(&normalized)));
        }
        "opacity" => {
            let Some(value) = rest.first().and_then(|s| s.parse::<i32>().ok()) else {
                say(host, state, "Usage: /rustematica opacity <0-255>");
                return true;
            };
            let value = value.clamp(0, 255) as u8;
            if crate::with_current_placement(state, |p| p.opacity = value).is_some() {
                let _ = state.save_persistent_state();
                say(host, state, format!("Placement opacity: {}", value));
            } else {
                say(host, state, "No active placement");
            }
        }
        "style" => {
            let requested = rest.first().map(|s| s.to_ascii_lowercase());
            let new_style = match requested.as_deref() {
                None => state
                    .current_placement_clone()
                    .map(|p| crate::next_render_style(&p.render_style)),
                Some(word) => RenderStyle::parse(word),
            };
            let Some(style) = new_style else {
                say(host, state, "Usage: /rustematica style [all|missing|wrong|outline|origin]");
                return true;
            };
            if crate::with_current_placement(state, |p| p.render_style = style.clone()).is_some() {
                let _ = state.save_persistent_state();
                say(host, state, format!("Render style: {}", style_to_string(&style)));
            } else {
                say(host, state, "No active placement");
            }
        }
        "compare" | "cmp" => {
            let requested = rest.first().map(|s| s.to_ascii_lowercase());
            let new_mode = match requested.as_deref() {
                None => state
                    .current_placement_clone()
                    .map(|p| crate::next_comparison_mode(&p.comparison_mode)),
                Some(word) => ComparisonMode::parse(word),
            };
            let Some(mode) = new_mode else {
                say(host, state, "Usage: /rustematica compare [off|on|highlight]");
                return true;
            };
            let Some(id) = state.current_placement else {
                say(host, state, "No active placement");
                return true;
            };
            state.update_placement(id, |p| p.comparison_mode = mode.clone());
            let _ = state.save_persistent_state();
            if mode == ComparisonMode::Off {
                say(host, state, "Compare mode: off");
            } else if crate::verify_placement(&*host, state, id) {
                let summary = state
                    .comparisons
                    .get(&id)
                    .map(|c| crate::report_summary(&c.report))
                    .unwrap_or_default();
                say(host, state, format!("Compare {} | {}", compare_to_string(&mode), summary));
            }
        }
        "verify" | "check" => {
            let Some(id) = state.current_placement else {
                say(host, state, "No active placement");
                return true;
            };
            if state
                .placement_clone(id)
                .map(|p| p.comparison_mode == ComparisonMode::Off)
                .unwrap_or(false)
            {
                state.update_placement(id, |p| p.comparison_mode = ComparisonMode::On);
            }
            let _ = state.save_persistent_state();
            if crate::verify_placement(&*host, state, id) {
                if let Some(cache) = state.comparisons.get(&id) {
                    say(host, state, format!("Verify: {}", crate::report_summary(&cache.report)));
                }
            } else if let Some(msg) = state.status_message.clone() {
                say(host, state, msg);
            }
        }
        "mode" => {
            let Some(pl) = state.current_placement_clone() else {
                say(host, state, "No active placement");
                return true;
            };
            if rest.is_empty() {
                say(
                    host,
                    state,
                    format!(
                        "Move mode: {} (moving={})",
                        pl.placement_mode.as_str(),
                        pl.moving
                    ),
                );
            } else {
                let Some(mode) = PlacementMode::parse(&rest[0]) else {
                    say(host, state, "Usage: /rustematica mode [free|crosshair]");
                    return true;
                };
                crate::set_move_mode(&*host, state, mode);
                if let Some(msg) = state.status_message.clone() {
                    say(host, state, msg);
                }
            }
        }
        "bind" => {
            let Some(mut pl) = state.current_placement_clone() else {
                say(host, state, "No active placement");
                return true;
            };
            let desired = match rest.first().map(|s| s.to_ascii_lowercase()) {
                None => None,
                Some(word) => match parse_bool(&word) {
                    Some(v) => Some(v),
                    None => {
                        say(host, state, "Usage: /rustematica bind [on|off]");
                        return true;
                    }
                },
            };
            if let Some(desired) = desired {
                if pl.moving != desired {
                    crate::toggle_moving(&*host, state);
                    pl = state.current_placement_clone().unwrap_or(pl);
                }
            } else {
                crate::toggle_moving(&*host, state);
                pl = state.current_placement_clone().unwrap_or(pl);
            }
            let msg = state
                .status_message
                .clone()
                .unwrap_or_else(|| format!("Moving={} origin=({},{},{})", pl.moving, pl.origin.x, pl.origin.y, pl.origin.z));
            say(host, state, msg);
        }
        "shift" | "offset" => {
            let Some(axis) = rest.first().map(|s| s.to_ascii_lowercase()) else {
                say(host, state, "Usage: /rustematica shift <x|y|z> <delta>");
                return true;
            };
            let Some(delta) = rest.get(1).and_then(|s| s.parse::<i32>().ok()) else {
                say(host, state, "Usage: /rustematica shift <x|y|z> <delta>");
                return true;
            };
            let (dx, dy, dz) = match axis.as_str() {
                "x" => (delta, 0, 0),
                "y" => (0, delta, 0),
                "z" => (0, 0, delta),
                _ => {
                    say(host, state, "Usage: /rustematica shift <x|y|z> <delta>");
                    return true;
                }
            };
            crate::shift_origin(state, dx, dy, dz);
            if let Some(msg) = state.status_message.clone() {
                say(host, state, msg);
            }
        }
        "visible" | "show" | "hide" => {
            let requested = rest.first().map(|s| s.to_ascii_lowercase());
            let value = if sub == "show" {
                Some(true)
            } else if sub == "hide" {
                Some(false)
            } else {
                match requested.as_deref() {
                    None => None,
                    Some(word) => match parse_bool(word) {
                        Some(v) => Some(v),
                        None => {
                            say(host, state, "Usage: /rustematica visible [on|off]");
                            return true;
                        }
                    },
                }
            };
            let result = crate::with_current_placement(state, |p| match value {
                Some(v) => p.visible = v,
                None => p.toggle_visibility(),
            });
            match result {
                Some(id) => {
                    let _ = state.save_persistent_state();
                    let visible = state
                        .placement_clone(id)
                        .map(|p| p.visible)
                        .unwrap_or(false);
                    say(
                        host,
                        state,
                        format!("Placement {}: {}", crate::short_uuid(&id), if visible { "visible" } else { "hidden" }),
                    );
                }
                None => say(host, state, "No active placement"),
            }
        }
        "easyplace" | "easy" => {
            let requested = rest.first().map(|s| s.to_ascii_lowercase());
            let value = match requested.as_deref() {
                None => !state.easy_place.active,
                Some(word) => match parse_bool(word) {
                    Some(v) => v,
                    None => {
                        say(host, state, "Usage: /rustematica easyplace [on|off]");
                        return true;
                    }
                },
            };
            if value {
                state.easy_place.start();
                state.easy_place_counter = 0;
                say(host, state, "Easy Place: ON (aim at the face next to a missing block)");
            } else {
                state.easy_place.stop();
                state.easy_place.target = None;
                say(host, state, "Easy Place: OFF");
            }
        }
        "settings" => reply_settings(host, state),
        "set" => {
            let Some(key) = rest.first().map(|s| s.to_ascii_lowercase()) else {
                say(host, state, "Usage: /rustematica set <key> <value>");
                return true;
            };
            let Some(value) = rest.get(1) else {
                say(host, state, "Usage: /rustematica set <key> <value>");
                return true;
            };
            let mut cfg = state.config.get();
            match key.as_str() {
                "ghost_opacity" | "opacity" => {
                    let Some(v) = value.parse::<i32>().ok() else {
                        say(host, state, "ghost_opacity must be 0-255");
                        return true;
                    };
                    let v = v.clamp(0, 255) as u8;
                    cfg.ghost_opacity = v;
                    state.config.set(cfg);
                    if let Some(id) = state.current_placement {
                        state.update_placement(id, |p| p.opacity = v);
                    }
                    let _ = state.save_persistent_state();
                    say(host, state, format!("ghost_opacity={}", v));
                }
                "easy_place_throttle" | "throttle" => {
                    let Some(v) = value.parse::<i32>().ok() else {
                        say(host, state, "easy_place_throttle must be 1-40");
                        return true;
                    };
                    let v = v.clamp(1, 40);
                    cfg.easy_place_throttle = v;
                    state.config.set(cfg);
                    let _ = state.save_persistent_state();
                    say(host, state, format!("easy_place_throttle={}", v));
                }
                "show_region_outline" | "outline" => {
                    let Some(v) = parse_bool(value) else {
                        say(host, state, "outline must be on/off");
                        return true;
                    };
                    cfg.show_region_outline = v;
                    state.config.set(cfg);
                    let _ = state.save_persistent_state();
                    say(host, state, format!("show_region_outline={}", if v { "on" } else { "off" }));
                }
                "show_block_outline" | "block_outline" | "blocks" | "borders" => {
                    let Some(v) = parse_bool(value) else {
                        say(host, state, "block_outline must be on/off");
                        return true;
                    };
                    cfg.show_block_outline = v;
                    state.config.set(cfg);
                    let _ = state.save_persistent_state();
                    say(host, state, format!("show_block_outline={}", if v { "on" } else { "off" }));
                }
                "show_origin_marker" | "origin" => {
                    let Some(v) = parse_bool(value) else {
                        say(host, state, "origin must be on/off");
                        return true;
                    };
                    cfg.show_origin_marker = v;
                    state.config.set(cfg);
                    let _ = state.save_persistent_state();
                    say(host, state, format!("show_origin_marker={}", if v { "on" } else { "off" }));
                }
                "author" => {
                    cfg.author = rest[1..].join(" ");
                    state.config.set(cfg.clone());
                    let _ = state.save_persistent_state();
                    say(host, state, format!("author={}", cfg.author));
                }
                "description" | "schema_description" => {
                    cfg.schema_description = rest[1..].join(" ");
                    state.config.set(cfg.clone());
                    let _ = state.save_persistent_state();
                    say(
                        host,
                        state,
                        format!("schema_description={}", cfg.schema_description),
                    );
                }
                "export_air" | "air" => {
                    let Some(v) = parse_bool(value) else {
                        say(host, state, "export_air must be on/off");
                        return true;
                    };
                    cfg.export_air = v;
                    state.config.set(cfg);
                    let _ = state.save_persistent_state();
                    say(host, state, format!("export_air={}", if v { "on" } else { "off" }));
                }
                "export_unloaded_mode" | "unloaded" => {
                    let Some(v) = value.parse::<i32>().ok() else {
                        say(host, state, "export_unloaded_mode must be 0 (error) or 1 (air)");
                        return true;
                    };
                    let v = if v == 1 { 1 } else { 0 };
                    cfg.export_unloaded_mode = v;
                    state.config.set(cfg);
                    let _ = state.save_persistent_state();
                    say(host, state, format!("export_unloaded_mode={v}"));
                }
                "enabled" => {
                    let Some(v) = parse_bool(value) else {
                        say(host, state, "enabled must be on/off");
                        return true;
                    };
                    cfg.enabled = v;
                    state.config.set(cfg);
                    let _ = state.save_persistent_state();
                    say(host, state, format!("enabled={}", if v { "on" } else { "off" }));
                }
                _ => {
                    say(
                        host,
                        state,
                        "Keys: ghost_opacity, easy_place_throttle, show_region_outline, show_block_outline, show_origin_marker, enabled, author, description, air, unloaded",
                    );
                }
            }
        }
        "materials" | "mats" => reply_materials(host, state, rest),
        "save" => {
            let ok = state.save_persistent_state();
            say(host, state, if ok { "Saved state.json and config.json" } else { "Save failed" });
        }
        "gui" | "open" => {
            if state.in_world && host.mod_screen_open(crate::MOD_ID) {
                state.status_message = Some("Screen opened".into());
            } else {
                say(host, state, "Cannot open screen now");
            }
        }
        "sel1" | "sel2" => {
            let point = if rest.len() == 3 {
                let base = crate::player_origin(host).unwrap_or(LocalBlockPos::new(0, 0, 0));
                let tokens: Vec<&str> = rest.iter().map(String::as_str).collect();
                match parse_coords(&tokens, base) {
                    Ok(p) => Some((p.x, p.y, p.z)),
                    Err(e) => {
                        say(host, state, format!("Selection point error: {e}"));
                        None
                    }
                }
            } else {
                let hit = host
                    .view_hit()
                    .map(|(_, h)| (h.block_x, h.block_y, h.block_z));
                hit.or_else(|| crate::player_origin(host).map(|p| (p.x, p.y, p.z)))
            };
            match point {
                Some((x, y, z)) => {
                    if sub == "sel1" {
                        state.selection_point1 = Some((x, y, z));
                        say(host, state, format!("Selection point 1: {}, {}, {}", x, y, z));
                    } else {
                        state.selection_point2 = Some((x, y, z));
                        say(host, state, format!("Selection point 2: {}, {}, {}", x, y, z));
                    }
                }
                None => say(host, state, "No target for selection point"),
            }
        }
        "clear-sel" | "clearsel" | "clear_sel" => {
            state.selection_point1 = None;
            state.selection_point2 = None;
            state.selections.clear();
            say(host, state, "Selection cleared");
        }
        "save-schema" | "saveschema" | "create-schema" | "createschema" | "export-schema" => {
            let Some(raw_name) = rest.first() else {
                say(host, state, "Usage: /rustematica save-schema <name> [confirm]");
                return true;
            };
            let confirm = rest.iter().skip(1).any(|word| {
                matches!(
                    word.to_ascii_lowercase().as_str(),
                    "confirm" | "overwrite" | "force" | "--force" | "yes"
                )
            });
            let trimmed = raw_name.trim();
            let base = trimmed
                .strip_suffix(".litematic")
                .or_else(|| trimmed.strip_suffix(".schem"))
                .unwrap_or(trimmed);
            let Some(path) = state.storage.schema_path(&format!("{base}.litematic")) else {
                say(host, state, "Invalid schema name");
                return true;
            };
            let (Some(p1), Some(p2)) = (state.selection_point1, state.selection_point2) else {
                say(
                    host,
                    state,
                    "Set two selection points first: G/H or /rustematica sel1 x y z, sel2 x y z",
                );
                return true;
            };
            let bounds = (
                p1.0.min(p2.0),
                p1.1.min(p2.1),
                p1.2.min(p2.2),
                p1.0.max(p2.0),
                p1.1.max(p2.1),
                p1.2.max(p2.2),
            );
            let dimension = state.dimension.clone();
            let Some(provider) = HostWorldProvider::new(&*host, &dimension) else {
                say(host, state, "World is not loaded yet");
                return true;
            };
            let cfg = state.config.get();
            let options = CaptureOptions {
                name: base.to_string(),
                author: cfg.author.clone(),
                description: cfg.schema_description.clone(),
                include_air: cfg.export_air,
                unloaded_as_air: cfg.export_unloaded_mode == 1,
            };
            match capture_region(&provider, bounds, &options) {
                Ok(schematic) => {
                    let blocks = schematic.total_block_count();
                    let volume = schematic
                        .regions
                        .first()
                        .map(|r| r.volume())
                        .unwrap_or(0);
                    match save_with_backup(&schematic, &path, confirm) {
                        Ok(outcome) => {
                            // Полный Reload сам перечитает перезаписанный файл и
                            // обновит размещения, ссылавшиеся на старую версию схемы.
                            crate::load_all_schemas_with_host(host, state);
                            if let Some(key) = state.find_schema_key(base) {
                                state.select_schema(&key);
                            }
                            let _ = state.save_persistent_state();
                            let backup = outcome
                                .backup
                                .as_ref()
                                .map(|p| format!(" (backup: {})", p.display()))
                                .unwrap_or_default();
                            say(
                                host,
                                state,
                                format!(
                                    "Saved schema '{}' ({blocks} blocks, {volume} cells) to {}{backup}",
                                    base,
                                    outcome.path.display()
                                ),
                            );
                        }
                        Err(e) => say(host, state, format!("Save schema failed: {e}")),
                    }
                }
                Err(e) => say(host, state, format!("Create schema failed: {e}")),
            }
        }
        _ => {
            say(
                host,
                state,
                format!("Unknown subcommand '{}'. Try /rustematica help", sub),
            );
        }
    }
    // Материалы могли устареть после смены текущего размещения/схемы.
    crate::gui::ensure_materials_cache(state);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_own_commands() {
        assert_eq!(extract_args("rustematica"), Some(vec![]));
        assert_eq!(
            extract_args("/rustematica add house 1 2 3"),
            Some(vec!["add".into(), "house".into(), "1".into(), "2".into(), "3".into()])
        );
        assert_eq!(extract_args("  /RUSTEMATICA help "), Some(vec!["help".into()]));
        assert_eq!(extract_args("/rtm shift x 2"), Some(vec!["shift".into(), "x".into(), "2".into()]));
        assert_eq!(extract_args("help"), None);
        assert_eq!(extract_args("rustematicaother"), None);
    }

    #[test]
    fn coordinates_support_tilde() {
        let base = LocalBlockPos::new(10, 64, -5);
        assert_eq!(
            parse_coords(&["~", "~2", "3"], base).unwrap(),
            LocalBlockPos::new(10, 66, 3)
        );
        assert_eq!(
            parse_coords(&["-1", "70", "~-3"], base).unwrap(),
            LocalBlockPos::new(-1, 70, -8)
        );
        assert!(parse_coords(&["1", "2"], base).is_err());
        assert!(parse_coords(&["x", "2", "3"], base).is_err());
    }

    #[test]
    fn bool_words_and_layer_text() {
        assert_eq!(parse_bool("ON"), Some(true));
        assert_eq!(parse_bool("off"), Some(false));
        assert_eq!(parse_bool("maybe"), None);
        assert_eq!(layer_to_string(&LayerMode::All), "all");
        assert_eq!(
            layer_to_string(&LayerMode::Range { min_layer: 1, max_layer: 4 }),
            "range 1..4"
        );
        assert_eq!(layer_to_string(&LayerMode::Single { layer: 2 }), "single 2");
    }

    #[test]
    fn usages_cover_help_and_numbers() {
        assert!(CLIENT_USAGES.iter().any(|u| *u == "rustematica help"));
        assert!(CLIENT_USAGES.iter().any(|u| *u == "rustematica add [schema:word]"));
        assert!(CLIENT_USAGES.iter().any(|u| *u == "rustematica verify"));
        assert!(CLIENT_USAGES.len() >= 30);
        for usage in CLIENT_USAGES {
            assert!(usage.starts_with("rustematica"));
        }
    }
}
