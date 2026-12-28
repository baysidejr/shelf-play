extends SceneTree
## AC-8 and AC-10: follows every way through both themes, on every sample library and both TV
## sizes, with only the arrows, OK and Back.
## Run: godot --headless --path godot --script res://tests/run_routes.gd

const TIME_LIMIT: float = 120.0
const SIZES: Array[Vector2i] = [Vector2i(1920, 1080), Vector2i(3840, 2160)]
const INPUTS: Array[String] = ["up", "down", "left", "right", "ok"]
const THEMES: Array[String] = ["stadia", "column", "xbox-series-style", "switch-style",
	"big-picture-style"]

var _failures: int = 0


func _initialize() -> void:
	# A script error stops the checks without ending the program.
	create_timer(TIME_LIMIT).timeout.connect(quit.bind(1))
	await process_frame
	var samples: Array[String] = []
	var directory: String = _root().path_join("fixtures/projections")
	for file: String in DirAccess.get_files_at(directory):
		samples.append(file.get_basename())
	_expect(samples.size() >= 11, "the samples are there: %s" % [samples])
	for name_of: String in samples:
		var launched: Array[Array] = []
		for theme: String in THEMES:
			for extent: Vector2i in SIZES:
				launched.append(_explore(theme, name_of, extent))
		for other: Array in launched:
			_expect(other == launched[0], "%s starts the same games in both themes: %s" % [
				name_of, launched])
	_check_themes_differ()
	_check_no_special_cases()
	if _failures == 0:
		print("All route checks passed")
	quit(1 if _failures > 0 else 0)


## Visits every state that the inputs can reach. Returns the games that Play can start.
func _explore(theme: String, name_of: String, extent: Vector2i) -> Array[String]:
	var where: String = "%s with %s at %d" % [theme, name_of, extent.y]
	var stage: SubViewport = SubViewport.new()
	stage.size = extent
	stage.size_2d_override = SIZES[0]
	stage.size_2d_override_stretch = true
	root.add_child(stage)
	var view: MediaThemeView = MediaThemeView.new()
	stage.add_child(view)
	var document: Dictionary = _read("themes/%s.theme.json" % theme)
	_expect(view.open_sample(document, name_of).is_empty(), "%s opens" % where)
	var start: MediaNavigator = view.navigator
	var seen: Dictionary[String, bool] = {_state(start): true}
	var queue: Array[MediaNavigator] = [start]
	var focused: Dictionary[String, bool] = {}
	var asked: Dictionary[String, bool] = {}
	var games: Dictionary[String, bool] = {}
	while not queue.is_empty():
		var from: MediaNavigator = queue.pop_back()
		focused["%s/%s" % [from.screen, from.focus]] = true
		_check_way_back(from, where)
		for input: String in INPUTS:
			var next: MediaNavigator = _copy(from)
			var depth: int = next._stack.size()
			for request: Dictionary in next.press(input):
				asked[request["action"]] = true
				if request["action"] in ["launch_selection", "play_event"]:
					games[request["workId"]] = true
			_expect(not next.is_disabled(next.focus), "%s: %s on %s stays usable" % [
				where, input, _state(from)])
			# The page count of a long text comes from drawing it.
			next.reader_pages = _pages_of(view, next)
			if next._stack.size() > depth:
				_check_back(from, next, where)
			if not seen.has(_state(next)):
				seen[_state(next)] = true
				queue.append(next)
	_check_reached(document, start, focused, asked, where)
	stage.free()
	print("%s: %d places" % [where, seen.size()])
	var found: Array[String] = games.keys()
	found.sort()
	return found


## Back from a new screen returns to the same control and item.
func _check_back(from: MediaNavigator, opened: MediaNavigator, where: String) -> void:
	var back: MediaNavigator = _copy(opened)
	back.press("back")
	# Choosing a card can also select its game, and that stays.
	var before: Array[String] = [from.screen, from.focus, from.focused_key()]
	var after: Array[String] = [back.screen, back.focus, back.focused_key()]
	_expect(before == after, "%s: Back from %s returns to %s, not %s" % [
		where, opened.screen, before, after])


## Back always ends on the first screen, where the host takes over.
func _check_way_back(from: MediaNavigator, where: String) -> void:
	var back: MediaNavigator = _copy(from)
	var requests: Array[Dictionary] = []
	for press: int in from._stack.size() + 1:
		requests = back.press("back")
	_expect(requests.size() == 1 and requests[0]["action"] == "open_system",
		"%s: Back leads out of %s" % [where, _state(from)])


func _check_reached(
	document: Dictionary,
	start: MediaNavigator,
	focused: Dictionary[String, bool],
	asked: Dictionary[String, bool],
	where: String
) -> void:
	var library: MediaLibraryView = start.library
	var story: bool = not library.items("history.events", start.work, "").is_empty()
	for screen: Dictionary in document["screens"]:
		var id: String = screen["id"]
		# With no games there is nothing to have details or a history.
		if library.is_empty() and id in ["details", "history"] or not story and id == "event":
			continue
		var any: bool = focused.keys().any(
			func(place: String) -> bool: return place.begins_with(id + "/"))
		_expect(any, "%s reaches %s" % [where, id])
		if library.is_empty() or not story:
			continue
		for node: Dictionary in screen["nodes"]:
			var kind: Dictionary = MediaThemeCatalog.DATA["components"][node["kind"]]
			var off: bool = node["kind"] == "gallery" and not _has_artifacts(library, start.work)
			if kind["focusable"] and not off:
				var place: String = "%s/%s" % [id, node["id"]]
				_expect(focused.has(place), "%s reaches %s" % [where, place])
	if library.is_empty():
		_expect(asked.has("add_sources"), "%s offers to add sources" % where)
	else:
		_expect(asked.has("open_sources"), "%s offers the copies of a game" % where)


func _has_artifacts(library: MediaLibraryView, work: String) -> bool:
	var events: MediaItems = library.items("history.events", work, "")
	for index: int in events.size():
		if not library.items("event.artifacts", work, events.key(index)).is_empty():
			return true
	return false


## The two themes start and move differently.
func _check_themes_differ() -> void:
	var first: Array[String] = []
	for theme: String in THEMES:
		var projection: Dictionary = _read("fixtures/projections/mixed.json")
		var navigator: MediaNavigator = MediaNavigator.new(
			_read("themes/%s.theme.json" % theme), MediaLibraryView.new(projection))
		var place: String = navigator.focus
		navigator.press("right")
		first.append("%s, then %s" % [place, navigator.focus])
	_expect(first[0] != first[1], "the themes differ: %s" % [first])


## One program shows every theme, so no theme's name appears in it.
func _check_no_special_cases() -> void:
	var folder: String = "res://addons/media_ui"
	for file: String in DirAccess.get_files_at(folder):
		if file.get_extension() == "gd":
			var source: String = FileAccess.get_file_as_string(folder.path_join(file)).to_lower()
			for theme: String in THEMES:
				_expect(not source.contains('"%s"' % theme), "%s names %s" % [file, theme])


## Everything that decides what an input does, except how the viewer got there.
func _state(from: MediaNavigator) -> String:
	return "/".join([from.screen, from.focus, from.focused_key(), from.in_filters, from.work,
		from.event, from.page_of(from.focus)])


func _copy(from: MediaNavigator) -> MediaNavigator:
	var copy: MediaNavigator = MediaNavigator.new(from._theme, from.library)
	for property: Dictionary in from.get_property_list():
		if property["usage"] & PROPERTY_USAGE_SCRIPT_VARIABLE:
			var name_of: String = property["name"]
			var value: Variant = from.get(name_of)
			if value is Dictionary:
				var map: Dictionary = value
				value = map.duplicate()
			elif value is Array:
				var list: Array = value
				value = list.duplicate()
			copy.set(name_of, value)
	return copy


var _measured: Dictionary[String, int] = {}


func _pages_of(view: MediaThemeView, navigator: MediaNavigator) -> Dictionary[String, int]:
	var pages: Dictionary[String, int] = {}
	for node: Dictionary in navigator.screen_nodes():
		if node["kind"] != "reader":
			continue
		var key: String = "%d/%s" % [view.get_instance_id(), navigator.event]
		if not _measured.has(key):
			var reader: MediaNodeView = MediaNodeView.create(node, view._style, navigator)
			reader.refresh()
			_measured[key] = navigator.reader_pages[str(node["id"])]
			reader.free()
		pages[node["id"]] = _measured[key]
	return pages


func _root() -> String:
	return ProjectSettings.globalize_path("res://").path_join("..")


func _read(path: String) -> Dictionary:
	return JSON.parse_string(FileAccess.get_file_as_string(_root().path_join(path)))


func _expect(condition: bool, message: String) -> void:
	if not condition:
		_failures += 1
		if _failures < 20:
			printerr("FAILED ", message)
