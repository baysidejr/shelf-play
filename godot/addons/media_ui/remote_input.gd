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


## Some receivers report one press twice, as a key and as a controller button.
const SAME_PRESS_MS: int = 80

static var _last: String = ""
static var _last_was_key: bool = false
static var _last_at: int = 0


## Like `name_of`, without the second report of a press.
static func read(event: InputEvent, now: int = Time.get_ticks_msec()) -> String:
	var input: String = name_of(event)
	if input.is_empty():
		return ""
	var is_key: bool = event is InputEventKey
	if input == _last and is_key != _last_was_key and now - _last_at < SAME_PRESS_MS:
		return ""
	_last = input
	_last_was_key = is_key
	_last_at = now
	return input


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
