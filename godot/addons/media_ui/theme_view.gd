@tool
class_name MediaThemeView
extends Control
## Draws a validated theme and routes remote input through its navigator.

## Something only the host may do, such as starting a game or opening a trusted sheet.
signal requested(request: Dictionary)

const MAX_TIMINGS: int = 1000
const LARGE_TEXT: float = 1.3

var navigator: MediaNavigator
## Set before `open` to show other pictures than the samples.
var art: MediaArtCache
## Microseconds from each input to the end of the frame that shows its result, newest last.
var timings: Array[int] = []

var _style: MediaThemeStyle
var _views: Dictionary[String, MediaNodeView] = {}
var _shown: String = ""
var _focused: String = ""
var _pressed_at: int = 0


## Returns the theme's problems. An error leaves the view as it was. A warning does not.
func open(
	theme: Dictionary,
	projection: Dictionary,
	reduced_motion: bool = false,
	text_scale: float = 1.0
) -> Array[Dictionary]:
	var issues: Array[Dictionary] = MediaThemeValidator.validate(theme)
	for issue: Dictionary in issues:
		if issue["severity"] == "error":
			return issues
	var canvas: Array = theme["canvas"]
	size = Vector2(float(canvas[0]), float(canvas[1]))
	_style = MediaThemeStyle.new(theme, reduced_motion, text_scale)
	if art == null:
		art = sample_art("")
	_style.art = art
	navigator = MediaNavigator.new(theme, MediaLibraryView.new(projection))
	_shown = ""
	_update()
	return issues


## Opens the theme on a sample library, with the display settings that the sample stands for.
func open_sample(theme: Dictionary, name_of: String) -> Array[Dictionary]:
	var text_scale: float = LARGE_TEXT if name_of == "large-text" else 1.0
	return open(theme, sample(name_of), name_of == "reduced-motion", text_scale)


## The samples live beside the Godot project, so this runs from a source checkout.
static func sample(name_of: String) -> Dictionary:
	var root: String = ProjectSettings.globalize_path("res://").path_join("..")
	var file: String = root.path_join("fixtures/projections/%s.json" % name_of)
	return JSON.parse_string(FileAccess.get_file_as_string(file))


## Pictures for the samples, and for a theme whose own pictures are in `assets`.
static func sample_art(assets: String) -> MediaArtCache:
	var root: String = ProjectSettings.globalize_path("res://").path_join("..")
	return MediaArtCache.new(assets, root.path_join("fixtures/art"))


func start_on(screen: String) -> void:
	navigator.start_on(screen)
	_update()


## Moves animations on, for previews that stop the clock.
func advance(seconds: float) -> void:
	for view: MediaNodeView in _views.values():
		view.advance(seconds)


func press(input: String) -> void:
	if _pressed_at == 0:
		_pressed_at = Time.get_ticks_usec()
		RenderingServer.frame_post_draw.connect(_record_timing, CONNECT_ONE_SHOT)
	var requests: Array[Dictionary] = navigator.press(input)
	_update()
	for request: Dictionary in requests:
		requested.emit(request)


func _input(event: InputEvent) -> void:
	var input: String = MediaRemoteInput.name_of(event)
	if navigator != null and not input.is_empty():
		get_viewport().set_input_as_handled()
		press(input)


func _draw() -> void:
	if _style != null:
		draw_rect(Rect2(Vector2.ZERO, size), _style.background)


func _update() -> void:
	if _shown != navigator.screen:
		_build()
	else:
		for view: MediaNodeView in _views.values():
			view.refresh()
	if _focused != navigator.focus:
		if _views.has(_focused):
			_views[_focused].set_focused(false)
		_focused = navigator.focus
		_views[_focused].set_focused(true)


func _build() -> void:
	for view: MediaNodeView in _views.values():
		remove_child(view)
		view.queue_free()
	_views.clear()
	_shown = navigator.screen
	_focused = ""
	for node: Dictionary in navigator.screen_nodes():
		var view: MediaNodeView = MediaNodeView.create(node, _style, navigator)
		_views[node["id"]] = view
		add_child(view)
	queue_redraw()


func _record_timing() -> void:
	timings.append(Time.get_ticks_usec() - _pressed_at)
	_pressed_at = 0
	if timings.size() > MAX_TIMINGS:
		timings.pop_front()
