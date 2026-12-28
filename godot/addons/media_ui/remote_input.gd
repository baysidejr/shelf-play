@tool
class_name MediaRemoteInput
extends RefCounted
## Turns keyboard, remote and controller events into the input names that themes understand.

const KEYS: Dictionary[Key, String] = {
	KEY_UP: "up",
	KEY_DOWN: "down",
	KEY_LEFT: "left",
	KEY_RIGHT: "right",
	KEY_ENTER: "ok",
	KEY_KP_ENTER: "ok",
	KEY_ESCAPE: "back",
	KEY_BACKSPACE: "back",
	KEY_BACK: "back",
	KEY_HOME: "home",
	KEY_MEDIAPLAY: "play",
	KEY_P: "play",
	KEY_MENU: "menu",
	KEY_M: "menu",
}
const BUTTONS: Dictionary[JoyButton, String] = {
	JOY_BUTTON_DPAD_UP: "up",
	JOY_BUTTON_DPAD_DOWN: "down",
	JOY_BUTTON_DPAD_LEFT: "left",
	JOY_BUTTON_DPAD_RIGHT: "right",
	JOY_BUTTON_A: "ok",
	JOY_BUTTON_B: "back",
	JOY_BUTTON_X: "play",
	JOY_BUTTON_START: "menu",
	JOY_BUTTON_GUIDE: "home",
}


## The left stick, with the inputs for each end.
const STICK: Dictionary[JoyAxis, Array] = {
	JOY_AXIS_LEFT_X: ["left", "right"],
	JOY_AXIS_LEFT_Y: ["up", "down"],
}
const TILTED: float = 0.6
## A stick that trembles at the edge counts once.
const UPRIGHT: float = 0.35

## Some receivers report one press twice, as a key and as a controller button.
const SAME_PRESS_MS: int = 80

static var _last: String = ""
static var _last_was_key: bool = false
static var _last_at: int = 0
## Which names the hints use: those of a controller, or those of a remote.
static var uses_controller: bool = true
static var _tilts: Dictionary[JoyAxis, int] = {}


## Like `name_of`, without the second report of a press.
static func read(event: InputEvent, now: int = Time.get_ticks_msec()) -> String:
	if event is InputEventJoypadMotion:
		return _tilt(event as InputEventJoypadMotion)
	var input: String = name_of(event)
	if input.is_empty():
		return ""
	var is_key: bool = event is InputEventKey
	uses_controller = not is_key
	if input == _last and is_key != _last_was_key and now - _last_at < SAME_PRESS_MS:
		return ""
	_last = input
	_last_was_key = is_key
	_last_at = now
	return input


## Answers once for each time that the stick leaves its middle.
static func _tilt(event: InputEventJoypadMotion) -> String:
	if not STICK.has(event.axis):
		return ""
	var before: int = _tilts.get(event.axis, 0)
	var now: int = int(signf(event.axis_value))
	if absf(event.axis_value) < (UPRIGHT if now == before else TILTED):
		now = 0
	_tilts[event.axis] = now
	return "" if now == 0 or now == before else str(STICK[event.axis][0 if now < 0 else 1])


## Returns an empty string for anything a theme does not use. Only directions repeat when held.
static func name_of(event: InputEvent) -> String:
	if event is InputEventKey:
		var key: InputEventKey = event
		var input: String = KEYS.get(key.keycode, "")
		if key.pressed and (not key.echo or input in MediaNavigator.DIRECTIONS):
			return input
	elif event is InputEventJoypadButton:
		var button: InputEventJoypadButton = event
		if button.pressed:
			return BUTTONS.get(button.button_index, "")
	return ""
