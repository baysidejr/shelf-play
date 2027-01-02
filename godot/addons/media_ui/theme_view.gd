@tool
class_name MediaThemeView
extends Control
## Draws a validated theme and routes remote input through its navigator.

## Something only the host may do, such as starting a game or opening a trusted sheet.
signal requested(request: Dictionary)

## After each input, once the screen shows its result.
signal moved

const MAX_TIMINGS: int = 1000
const LARGE_TEXT: float = 1.3
const SAMPLE_TIME: String = "8:30 PM"

var navigator: MediaNavigator
## Set before `open` to show other pictures than the samples.
var art: MediaArtCache
## Microseconds from each input to the end of the frame that shows its result, newest last.
var timings: Array[int] = []

var _style: MediaThemeStyle
var _views: Dictionary[String, MediaNodeView] = {}
var _page: MediaAmbientView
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
	if _page != null:
		_page.queue_free()
	_page = MediaAmbientView.new()
	_page.style = _style
	_page.navigator = navigator
	_page.size = size
	add_child(_page, false, INTERNAL_MODE_FRONT)
	_update()
	return issues


## Opens the theme on a sample library, with the display settings that the sample stands for.
## `history` replaces the sample's own. See `with_history`.
func open_sample(
	theme: Dictionary, name_of: String, history: Dictionary = {}
) -> Array[Dictionary]:
	var text_scale: float = LARGE_TEXT if name_of == "large-text" else 1.0
	var projection: Dictionary = sample(name_of)
	if not history.is_empty() and name_of != "no-story":
		projection = with_history(projection, name_of, history)
	var issues: Array[Dictionary] = open(theme, projection, name_of == "reduced-motion", text_scale)
	if navigator != null:
		navigator.library.sample_time = SAMPLE_TIME
		_update()
	return issues


## One of the samples that belong to this app.
static func sample(name_of: String) -> Dictionary:
	var root: String = MediaFiles.root()
	var file: String = root.path_join("fixtures/projections/%s.json" % name_of)
	return JSON.parse_string(FileAccess.get_file_as_string(file))


## Puts a draft into a sample library and selects its game. `history` has the draft's `id`, its
## `workId`, and `view`, which is what the TV gets. A game that the samples lack gets its `title`.
static func with_history(
	projection: Dictionary, name_of: String, history: Dictionary
) -> Dictionary:
	var result: Dictionary = projection.duplicate(true)
	var view: Dictionary = history["view"].duplicate(true)
	for chapter: Dictionary in view["chapters"]:
		for event: Dictionary in chapter["events"]:
			_spoil(event, name_of)
	result["histories"] = {history["id"]: view}
	var work: String = history["workId"]
	var known: bool = false
	for card: Dictionary in result["cards"]:
		card["historyId"] = history["id"] if card["id"] == work else null
		known = known or card["id"] == work
	if not known:
		result["cards"].append({
			"id": work, "kind": "game", "title": history.get("title", work.capitalize()), "providers": [],
			"available": false, "artId": null, "historyId": history["id"],
		})
	result["recent"].erase(work)
	result["recent"].push_front(work)
	result["selection"] = work
	return result


## Two samples stand for something that is missing.
static func _spoil(event: Dictionary, name_of: String) -> void:
	if name_of == "no-edition" and event.has("playWorkId"):
		event["editionId"] = "missing-edition"
	elif name_of == "missing-artifact":
		for artifact: Dictionary in event["artifacts"]:
			artifact["assetId"] = "missing-image"


## Pictures for the samples, and for a theme whose own pictures are in `assets`.
static func sample_art(assets: String) -> MediaArtCache:
	var root: String = MediaFiles.root()
	var samples: String = root.path_join("fixtures/art")
	# A draft history also uses pictures from `assets`.
	return MediaArtCache.new([assets], [samples, assets])


## Shows a library that changed, in the same place.
func use_library(library: MediaLibraryView) -> void:
	navigator.use_library(library)
	_update()


## Goes to an anchor that this or another theme gave.
func return_to(place: Dictionary) -> void:
	navigator.return_to(place)
	_update()


## Colors and type of the theme, for a screen of the TV app itself.
func look() -> MediaThemeStyle:
	return _style


## Takes the focus back after something else was in front.
func take_focus() -> void:
	_views[_focused].set_focused(true)


func start_on(screen: String, event: String = "") -> void:
	navigator.start_on(screen, event)
	_update()


## Moves animations on, for previews that stop the clock.
func advance(seconds: float) -> void:
	_page.advance(seconds)
	for view: MediaNodeView in _views.values():
		view.advance(seconds)


func press(input: String) -> void:
	if _pressed_at == 0:
		_pressed_at = Time.get_ticks_usec()
		RenderingServer.frame_post_draw.connect(_record_timing, CONNECT_ONE_SHOT)
	var requests: Array[Dictionary] = navigator.press(input)
	_update()
	moved.emit()
	for request: Dictionary in requests:
		requested.emit(request)


func _input(event: InputEvent) -> void:
	var input: String = MediaRemoteInput.read(event)
	if navigator != null and not input.is_empty():
		get_viewport().set_input_as_handled()
		press(input)


func _update() -> void:
	_page.refresh()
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


func _record_timing() -> void:
	timings.append(Time.get_ticks_usec() - _pressed_at)
	_pressed_at = 0
	if timings.size() > MAX_TIMINGS:
		timings.pop_front()
