class_name EditorScreen
extends PanelContainer
## Theme Studio inside the TV app, with the library of this TV. It is made for a keyboard and a mouse.
## A controller or remote can only leave it, and try a theme.

## Says whether something new is on the TV now.
signal closed(shows_result: bool)

## Somebody who uses a mouse at a TV sits closer than on the sofa, and further away than at a desk.
const ZOOM: float = 1.25
const LARGE_ZOOM: float = 1.5
const EDGE: int = 12
const INK: Color = Color("#E8EAED")
const BACK: Color = Color("#33373E")

## The same as last time, until the app closes.
static var _last_project: String = ""

var studio: Studio

var _host: LiveHost
var _leaving: bool = false


func _init(host: LiveHost) -> void:
	_host = host
	set_anchors_preset(Control.PRESET_FULL_RECT)
	var back: StyleBoxFlat = StyleBoxFlat.new()
	back.bg_color = BACK
	back.set_content_margin_all(EDGE)
	add_theme_stylebox_override("panel", back)
	studio = Studio.new(_install)
	studio.stories.library = host.library.view
	studio.size_flags_vertical = Control.SIZE_EXPAND_FILL
	var column: VBoxContainer = VBoxContainer.new()
	var bar: HBoxContainer = HBoxContainer.new()
	var title: Label = StudioUi.title("Theme editor")
	title.add_theme_color_override("font_color", INK)
	title.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	bar.add_child(title)
	bar.add_child(StudioUi.button(
		"Back to Media Center", "Escape. Everything is saved as you go.", leave))
	column.add_child(bar)
	column.add_child(studio)
	add_child(column)


func _ready() -> void:
	get_window().content_scale_factor = LARGE_ZOOM if _host.text_scale > 1.0 else ZOOM
	studio.start(workspace(_host.client.data), _last_project)


## Beside the library, which is where Theme Studio keeps it too.
static func workspace(data: String) -> String:
	return data.trim_suffix("/").get_base_dir().path_join("workspace") if MediaFiles.is_packaged() \
		else data.path_join("workspace")


func leave(shows_result: bool = false) -> void:
	if _leaving:
		return
	_leaving = true
	if studio.project != null:
		_last_project = studio.project.id
	studio.stop_trying()
	studio.stories.stop_trying()
	await studio.finish()
	get_window().content_scale_factor = 1.0
	closed.emit(shows_result)


## Takes the focus back after a sheet.
func take_focus() -> void:
	studio.canvas.grab_focus()


## A direction that somebody holds on a controller.
func press(input: String) -> void:
	if studio.is_trying():
		studio.press(input)


func _input(event: InputEvent) -> void:
	if _host.sheet != null or event is not InputEventJoypadButton:
		return
	var click: InputEventJoypadButton = event
	if not click.pressed:
		return
	if studio.is_trying():
		# B goes back in the theme, so this one stops.
		if click.button_index == JOY_BUTTON_BACK:
			get_viewport().set_input_as_handled()
			studio.stop_trying()
			studio.stories.stop_trying()
	elif click.button_index in [JOY_BUTTON_B, JOY_BUTTON_GUIDE]:
		get_viewport().set_input_as_handled()
		leave()


## Escape and the Back button of a remote, unless a field or a drag has a use for it.
func _unhandled_key_input(event: InputEvent) -> void:
	var key: InputEventKey = event
	if key.pressed and not key.echo and key.keycode in [KEY_ESCAPE, KEY_BACK] \
		and _host.sheet == null and not studio.is_trying():
		get_viewport().set_input_as_handled()
		leave()


func _install(path: String) -> void:
	if await _host.packages.install(path):
		await leave(true)
