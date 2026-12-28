class_name HeldDirection
extends Node
## Repeats a direction while somebody holds the pad or stick of a controller. A keyboard does that by itself.

const FIRST_SECONDS: float = 0.4
const NEXT_SECONDS: float = 0.09

var _host: LiveHost
var _held: String = ""
var _left: float = 0.0


func _init(host: LiveHost) -> void:
	_host = host


func _process(delta: float) -> void:
	var now: String = "" if _host.is_away() else _direction()
	if now != _held:
		_held = now
		_left = FIRST_SECONDS
	elif not now.is_empty():
		_left -= delta
		if _left <= 0.0:
			_left = NEXT_SECONDS
			_host.wake()
			_host.repeat(now)


static func _direction() -> String:
	for pad: int in Input.get_connected_joypads():
		for button: JoyButton in MediaRemoteInput.BUTTONS:
			var input: String = MediaRemoteInput.BUTTONS[button]
			if input in MediaNavigator.DIRECTIONS and Input.is_joy_button_pressed(pad, button):
				return input
		for axis: JoyAxis in MediaRemoteInput.STICK:
			var tilt: float = Input.get_joy_axis(pad, axis)
			if absf(tilt) >= MediaRemoteInput.TILTED:
				return MediaRemoteInput.STICK[axis][0 if tilt < 0.0 else 1]
	return ""
