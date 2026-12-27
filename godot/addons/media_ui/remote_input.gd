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
