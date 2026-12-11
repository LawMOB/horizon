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
        Control::Debug => return None,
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
    "custom_blank",
    "custom_blank_pressed",
    "custom_cross",
    "custom_cross_pressed",
    "stick",
    "stick_knob",
];

/// Artwork shared with the editable controls in horizon-client-input.
pub fn input_button_sprite(
    button: horizon_client_input::touch::TouchButton,
    pressed: bool,
) -> &'static str {
    use horizon_client_input::touch::TouchButton;
    let control = match button {
        TouchButton::Jump => Control::Jump,
        TouchButton::Sneak => Control::Sneak,
        TouchButton::Attack => Control::Attack,
        TouchButton::Use => Control::Use,
        TouchButton::Inventory => Control::Inventory,
        TouchButton::Chat => Control::Chat,
        TouchButton::Perspective => Control::Perspective,
        TouchButton::Pause => Control::Pause,
        TouchButton::Sprint => Control::Sprint,
        TouchButton::Debug => return plate_sprite(pressed),
        TouchButton::Drop => return if pressed {
            "horizon:gui/sprites/touch/drop_pressed"
        } else {
            "horizon:gui/sprites/touch/drop"
        },
    };
    button_sprite(control, pressed).unwrap_or_else(|| plate_sprite(pressed))
}

/// The Bedrock cross used by both editable Escape buttons.
pub fn escape_sprite(pressed: bool) -> &'static str {
    if pressed {
        "horizon:gui/sprites/touch/custom_cross_pressed"
    } else {
        "horizon:gui/sprites/touch/custom_cross"
    }
}
