//! Bedrock touchscreen artwork and the atlas names used by the touch HUD.
//!
//! The PNGs retain Mojang's separate terms and attribution in `bedrock/`.
use super::Control;

pub const STICK: &str = "horizon:gui/sprites/touch/stick";
pub const STICK_KNOB: &str = "horizon:gui/sprites/touch/stick_knob";

/// Bedrock art for controls that have a matching supplied icon.
pub fn button_sprite(control: Control, pressed: bool) -> Option<&'static str> {
    let name = match control {
        Control::Sprint => "sprint",
        Control::Jump => "jump",
        Control::Sneak => "sneak",
        Control::Attack => "attack",
        Control::Use => "use",
        Control::Chat => "chat",
        Control::Pause => "pause",
        Control::Inventory => "inventory",
        Control::Debug => "debug",
        Control::Perspective => "camera",
        Control::Move | Control::Settings | Control::Offhand | Control::Shield => return None,
    };
    Some(match (name, pressed) {
        ("sprint", false) => "horizon:gui/sprites/touch/sprint",
        ("sprint", true) => "horizon:gui/sprites/touch/sprint_pressed",
        ("jump", false) => "horizon:gui/sprites/touch/jump",
        ("jump", true) => "horizon:gui/sprites/touch/jump_pressed",
        ("sneak", false) => "horizon:gui/sprites/touch/sneak",
        ("sneak", true) => "horizon:gui/sprites/touch/sneak_pressed",
        ("attack", false) => "horizon:gui/sprites/touch/attack",
        ("attack", true) => "horizon:gui/sprites/touch/attack_pressed",
        ("use", false) => "horizon:gui/sprites/touch/use",
        ("use", true) => "horizon:gui/sprites/touch/use_pressed",
        ("chat", false) => "horizon:gui/sprites/touch/chat",
        ("chat", true) => "horizon:gui/sprites/touch/chat_pressed",
        ("pause", false) => "horizon:gui/sprites/touch/pause",
        ("pause", true) => "horizon:gui/sprites/touch/pause_pressed",
        ("inventory", false) => "horizon:gui/sprites/touch/inventory",
        ("inventory", true) => "horizon:gui/sprites/touch/inventory_pressed",
        ("debug", false) => "horizon:gui/sprites/touch/debug",
        ("debug", true) => "horizon:gui/sprites/touch/debug_pressed",
        ("camera", false) => "horizon:gui/sprites/touch/camera",
        ("camera", true) => "horizon:gui/sprites/touch/camera_pressed",
        _ => unreachable!(),
    })
}

pub fn plate_sprite(pressed: bool) -> &'static str {
    if pressed {
        "horizon:gui/sprites/touch/custom_blank_pressed"
    } else {
        "horizon:gui/sprites/touch/custom_blank"
    }
}

macro_rules! sprites {
    ($($name:literal),* $(,)?) => {
        &[$((
            concat!("horizon:gui/sprites/touch/", $name),
            include_bytes!(concat!("bedrock/", $name, ".png")) as &[u8],
        )),*]
    };
}

/// Images included in the GUI atlas for touch controls.
pub(crate) const SPRITES: &[(&str, &[u8])] = sprites![
    "attack",
    "attack_pressed",
    "use",
    "use_pressed",
    "jump",
    "jump_pressed",
    "sneak",
    "sneak_pressed",
    "sprint",
    "sprint_pressed",
    "pause",
    "pause_pressed",
    "inventory",
    "inventory_pressed",
    "chat",
    "chat_pressed",
    "camera",
    "camera_pressed",
    "drop",
    "drop_pressed",
    "debug",
    "debug_pressed",
    "custom_blank",
    "custom_blank_pressed",
    "stick",
    "stick_knob",
];
