//! The controller. It has a thread of its own, which wakes up the window.

use std::time::{Duration, Instant};

use gilrs::{Axis, Button, EventType, Gilrs};

use crate::Input;

/// Smaller moves are a stick at rest.
const REST: f32 = 0.18;
const FRAME: Duration = Duration::from_millis(8);
const IDLE: Duration = Duration::from_millis(100);
const FIRST_REPEAT: Duration = Duration::from_millis(400);
const REPEAT: Duration = Duration::from_millis(110);

/// Runs until `send` says that the window is gone.
pub fn listen(send: impl Fn(Input) -> bool) {
    let mut pads = match Gilrs::new() {
        Ok(pads) => pads,
        // A remote or keyboard still works.
        Err(error) => return eprintln!("store-window: no controller: {error}"),
    };
    let mut held: Option<(Button, Instant)> = None;
    let mut moves = false;
    loop {
        let wait = if moves { FRAME } else { IDLE };
        let mut event = pads.next_event_blocking(Some(wait));
        while let Some(gilrs::Event { event: what, .. }) = event {
            match what {
                EventType::ButtonPressed(button, _) => {
                    if let Some(name) = name(button) {
                        if is_direction(button) {
                            held = Some((button, Instant::now() + FIRST_REPEAT));
                        }
                        if !send(Input::Press(name)) {
                            return;
                        }
                    }
                }
                EventType::ButtonReleased(button, _)
                    if held.is_some_and(|(old, _)| old == button) =>
                {
                    held = None;
                }
                EventType::Disconnected => held = None,
                _ => {}
            }
            event = pads.next_event();
        }
        if let Some((button, next)) = &mut held
            && Instant::now() >= *next
        {
            *next = Instant::now() + REPEAT;
            if let Some(name) = name(*button)
                && !send(Input::Press(name))
            {
                return;
            }
        }
        let sum = |axis| -> f32 { pads.gamepads().map(|(_, pad)| bend(pad.value(axis))).sum() };
        let pointer = (sum(Axis::LeftStickX), -sum(Axis::LeftStickY));
        let scroll = -sum(Axis::RightStickY);
        moves = pointer != (0.0, 0.0) || scroll != 0.0;
        // A press that is held needs the short wait too, or it would repeat late.
        if moves && !send(Input::Sticks { pointer, scroll }) {
            return;
        }
        moves |= held.is_some();
    }
}

/// Slow near the middle, for small links, and fast at the edge.
fn bend(value: f32) -> f32 {
    if value.abs() < REST {
        return 0.0;
    }
    let share = (value.abs() - REST) / (1.0 - REST);
    share.min(1.0).powi(2).copysign(value)
}

fn is_direction(button: Button) -> bool {
    matches!(
        button,
        Button::DPadUp | Button::DPadDown | Button::DPadLeft | Button::DPadRight
    )
}

/// The same buttons as in the TV app, and what only a web page needs.
fn name(button: Button) -> Option<&'static str> {
    Some(match button {
        Button::DPadUp => "up",
        Button::DPadDown => "down",
        Button::DPadLeft => "left",
        Button::DPadRight => "right",
        Button::South => "ok",
        Button::East => "back",
        Button::West => "x",
        Button::North => "y",
        Button::LeftTrigger => "lb",
        Button::RightTrigger => "rb",
        Button::Start => "menu",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stick_at_rest_moves_nothing() {
        assert_eq!(bend(0.1), 0.0);
        assert_eq!(bend(-0.17), 0.0);
        assert_eq!(bend(1.0), 1.0);
        assert_eq!(bend(-1.0), -1.0);
        assert!(bend(0.5) > 0.0 && bend(0.5) < 0.25);
    }
}
