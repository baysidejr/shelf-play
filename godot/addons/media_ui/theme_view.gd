@tool
class_name MediaThemeView
extends Control
## Draws a validated theme and routes remote input through its navigator.

## Something only the host may do, such as starting a game or opening a trusted sheet.
signal requested(request: Dictionary)

const MAX_TIMINGS: int = 1000

var navigator: MediaNavigator
## Microseconds from each input to the end of the frame that shows its result, newest last.
var timings: Array[int] = []

var _style: MediaThemeStyle
var _views: Dictionary[String, MediaNodeView] = {}
var _shown: String = ""
var _focused: String = ""
var _pressed_at: int = 0


## Returns the theme's problems. An error leaves the view as it was. A warning does not.
func open(theme: Dictionary, projection: Dictionary, reduced_motion: bool = false) -> Array[Dictionary]:
	var issues: Array[Dictionary] = MediaThemeValidator.validate(theme)
	for issue: Dictionary in issues:
		if issue["severity"] == "error":
			return issues
	var canvas: Array = theme["canvas"]
	size = Vector2(float(canvas[0]), float(canvas[1]))
	_style = MediaThemeStyle.new(theme, reduced_motion)
	navigator = MediaNavigator.new(theme, MediaLibraryView.new(projection))
	_shown = ""
	_update()
	return issues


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
