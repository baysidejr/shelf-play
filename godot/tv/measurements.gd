class_name Measurements
extends Node
## What `media-center-measure` cannot see from outside: when the first screen takes input, how evenly
## frames come, and how long a press or another theme takes. Writes it to a file.

const PRESS_FRAMES: int = 6
const SWITCHES: int = 50
const THEMES: Array[String] = ["stadia", "column"]
## Turns of the walk through the screens, as the screen, the key and how often it is pressed.
const WALK: Array[Array] = [
	["games", "down", 50], ["games", "up", 50], ["home", "down", 5], ["details", "down", 5],
	["history", "right", 12], ["home", "right", 5],
]

var _live: LiveHost
var _view: MediaThemeView
var _file: String
## Zero stops after the first screen.
var _minutes: float
var _draws: bool = false
var _last_frame: int = 0
var _frames: PackedFloat32Array = []


func _init(live: LiveHost, view: MediaThemeView, file: String, minutes: float) -> void:
	_live = live
	_view = view
	_file = file
	_minutes = minutes


func _ready() -> void:
	while _view.navigator == null:
		await get_tree().process_frame
	await RenderingServer.frame_post_draw
	var report: Dictionary = {"ready": Time.get_unix_time_from_system()}
	if _minutes > 0.0:
		await _until_complete()
		report["complete"] = Time.get_unix_time_from_system()
		report["titles"] = _live.library.size()
		report["screen"] = _screen()
		await _walk(Time.get_ticks_msec() + int(_minutes * 60_000.0))
		report["frames"] = _frames
		var used: int = RenderingServer.get_rendering_info(
			RenderingServer.RENDERING_INFO_VIDEO_MEM_USED)
		report["graphicsMemory"] = used / 1048576.0
		report["presses"] = _view.timings.map(_in_milliseconds)
		report["switches"] = await _switch_themes()
		_view.start_on("home")
	_save(report)
	if _minutes == 0.0:
		get_tree().quit()
		return
	# After the static screen, the same in the background.
	while not FileAccess.file_exists(_file + ".minimize"):
		await get_tree().create_timer(1.0).timeout
	get_window().mode = Window.MODE_MINIMIZED


func _process(_delta: float) -> void:
	if _draws:
		# The TV app only draws what changed. A film of the whole walk shows every late frame.
		_view.queue_redraw()


func _until_complete() -> void:
	while not _live.library.is_complete:
		await get_tree().process_frame


func _walk(end: int) -> void:
	RenderingServer.frame_post_draw.connect(_on_drawn)
	_draws = true
	while Time.get_ticks_msec() < end:
		for turn: Array in WALK:
			_view.start_on(str(turn[0]))
			for press: int in int(turn[2]):
				_view.press(str(turn[1]))
				for frame: int in PRESS_FRAMES:
					await get_tree().process_frame
	_draws = false
	RenderingServer.frame_post_draw.disconnect(_on_drawn)


func _on_drawn() -> void:
	var now: int = Time.get_ticks_usec()
	if _last_frame > 0:
		_frames.append((now - _last_frame) / 1000.0)
	_last_frame = now


## Each from the choice to the first frame of the other theme.
func _switch_themes() -> Array[float]:
	var times: Array[float] = []
	for number: int in SWITCHES:
		var start: int = Time.get_ticks_usec()
		var wanted: Dictionary = {"mode": "fixed", "themeId": THEMES[(number + 1) % 2],
			"pool": THEMES, "avoidRepeat": true}
		await _live.client.write("/appearance", wanted, "", HTTPClient.METHOD_PUT)
		await _live.show_theme()
		times.append(_in_milliseconds(Time.get_ticks_usec() - start))
	return times


func _screen() -> Dictionary:
	var hertz: float = DisplayServer.screen_get_refresh_rate()
	return {
		"video": RenderingServer.get_video_adapter_name(),
		"renderer": RenderingServer.get_current_rendering_method(),
		"width": get_window().size.x,
		"height": get_window().size.y,
		# Zero if the screen does not say.
		"hertz": hertz if is_finite(hertz) else 0.0,
	}


func _save(report: Dictionary) -> void:
	# Whoever waits for the file must not find half of it.
	var part: String = _file + ".part"
	var file: FileAccess = FileAccess.open(part, FileAccess.WRITE)
	file.store_string(JSON.stringify(report))
	file.close()
	DirAccess.rename_absolute(part, _file)


static func _in_milliseconds(microseconds: int) -> float:
	return microseconds / 1000.0
