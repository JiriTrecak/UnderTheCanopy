//! World input events: what the match reacts to once the UI has declined an event.
//! Keys are physical and named by the bindings' one key table (`settings::keys`, the
//! `KeyboardEvent.code` names `"KeyA"`, `"Digit1"`, `"F1"`, `"Escape"`), so bindings
//! follow key positions, not the keyboard layout, and every bindable key reaches the
//! match.

use glam::Vec2;
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    keyboard::PhysicalKey,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    /// Command on macOS.
    pub logo: bool,
}

impl Mods {
    /// Control group assignment: Control, or Command on macOS.
    pub fn command(&self) -> bool {
        self.ctrl || self.logo
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// Physical pixels.
    PointerMoved(Vec2),
    PointerLeft,
    Button {
        button: Button,
        pressed: bool,
    },
    Key {
        /// The key's code in the bindings' table (`settings::keys`).
        key: &'static str,
        pressed: bool,
        repeat: bool,
    },
    Modifiers(Mods),
    /// The window lost focus: held keys and drags end.
    FocusLost,
}

/// The world input of a window event.
pub fn translate(event: &WindowEvent) -> Option<Input> {
    Some(match event {
        WindowEvent::CursorMoved { position, .. } => {
            Input::PointerMoved(Vec2::new(position.x as f32, position.y as f32))
        }
        WindowEvent::CursorLeft { .. } => Input::PointerLeft,
        WindowEvent::MouseInput { state, button, .. } => Input::Button {
            button: match button {
                MouseButton::Left => Button::Left,
                MouseButton::Right => Button::Right,
                MouseButton::Middle => Button::Middle,
                _ => return None,
            },
            pressed: *state == ElementState::Pressed,
        },
        WindowEvent::ModifiersChanged(m) => {
            let s = m.state();
            Input::Modifiers(Mods {
                shift: s.shift_key(),
                ctrl: s.control_key(),
                alt: s.alt_key(),
                logo: s.super_key(),
            })
        }
        WindowEvent::KeyboardInput { event, .. } => {
            let PhysicalKey::Code(code) = event.physical_key else {
                return None;
            };
            Input::Key {
                key: crate::settings::keys::code_name(code)?,
                pressed: event.state == ElementState::Pressed,
                repeat: event.repeat,
            }
        }
        WindowEvent::Focused(false) => Input::FocusLost,
        _ => return None,
    })
}
