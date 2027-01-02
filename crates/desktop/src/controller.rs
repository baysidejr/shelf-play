//! What somebody presses on a controller while a program without a clue about controllers is in front.

use std::io;
use std::time::Duration;

use gilrs::{Axis, Button, EventType, Gilrs};

/// The buttons have the names of an Xbox controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Y,
    LeftBumper,
    RightBumper,
    Menu,
}

const LOOK: Duration = Duration::from_millis(200);
const TILTED: f32 = 0.6;
/// A stick that trembles at the edge counts once.
const UPRIGHT: f32 = 0.35;

/// Calls `pressed` for each press until `is_over`. What reads the controllers stays in this thread, so it waits.
pub fn follow_controllers(
    is_over: impl Fn() -> bool,
    mut pressed: impl FnMut(Press),
) -> io::Result<()> {
    let mut pads = Gilrs::new().map_err(|error| io::Error::other(error.to_string()))?;
    let mut stick = Stick::default();
    while !is_over() {
        let mut event = pads.next_event_blocking(Some(LOOK));
        while let Some(gilrs::Event { event: what, .. }) = event {
            let press = match what {
                EventType::ButtonPressed(button, _) => press(button),
                EventType::AxisChanged(axis, tilt, _) => stick.moved(axis, tilt),
                _ => None,
            };
            if let Some(press) = press {
                pressed(press);
            }
            event = pads.next_event();
        }
    }
    Ok(())
}

fn press(button: Button) -> Option<Press> {
    Some(match button {
        Button::DPadUp => Press::Up,
        Button::DPadDown => Press::Down,
        Button::DPadLeft => Press::Left,
        Button::DPadRight => Press::Right,
        Button::South => Press::A,
        Button::East => Press::B,
        Button::West => Press::X,
        Button::North => Press::Y,
        Button::LeftTrigger => Press::LeftBumper,
        Button::RightTrigger => Press::RightBumper,
        Button::Start => Press::Menu,
        _ => return None,
    })
}

/// Answers once for each time that the left stick leaves its middle.
#[derive(Default)]
struct Stick {
    across: Option<Press>,
    along: Option<Press>,
}

impl Stick {
    fn moved(&mut self, axis: Axis, tilt: f32) -> Option<Press> {
        let (before, low, high) = match axis {
            Axis::LeftStickX => (&mut self.across, Press::Left, Press::Right),
            Axis::LeftStickY => (&mut self.along, Press::Down, Press::Up),
            _ => return None,
        };
        let way = if tilt < 0.0 { low } else { high };
        let enough = if *before == Some(way) {
            UPRIGHT
        } else {
            TILTED
        };
        let now = (tilt.abs() >= enough).then_some(way);
        let is_new = now != *before;
        *before = now;
        now.filter(|_| is_new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stick_counts_once_for_each_tilt() {
        let mut stick = Stick::default();
        let tilts = [0.3, 0.7, 0.5, 0.8, 0.1, -0.9, 0.9];
        let heard: Vec<_> = tilts
            .into_iter()
            .filter_map(|tilt| stick.moved(Axis::LeftStickX, tilt))
            .collect();
        assert_eq!(heard, [Press::Right, Press::Left, Press::Right]);
        assert_eq!(stick.moved(Axis::LeftStickY, 1.0), Some(Press::Up));
        assert_eq!(stick.moved(Axis::RightStickY, 1.0), None);
    }
}
