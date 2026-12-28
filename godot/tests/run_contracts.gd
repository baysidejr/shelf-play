extends SceneTree
## Checks the Godot side of the shared contracts.
## Run: godot --headless --path godot --script res://tests/run_contracts.gd

var _failures: int = 0
var _finished: bool = false


func _initialize() -> void:
	_check_conformance()
	_check_themes()
	_check_navigation()
	_check_sounds()
	for sample: String in MediaThemeCatalog.DATA["enums"]["fixture"]:
		_check_projection(sample, 0 if sample == "empty" else 4)
	_check_isolation()
	if _failures > 0:
		printerr("%d contract check(s) failed" % _failures)
	else:
		print("All Godot contract checks passed on ", OS.get_name())
	_finished = true
	quit(1 if _failures > 0 else 0)


## A script error can cut `_initialize` short, which would otherwise leave the run hanging.
func _process(_delta: float) -> bool:
	if not _finished:
		printerr("The checks did not finish")
		quit(1)
	return true


func _check_conformance() -> void:
	var file: Dictionary = _read("fixtures/conformance/theme-cases.json")
	var base: Dictionary = _read(str(file["base"]))
	var cases: Array = file["cases"]
	_expect(cases.size() > 0, "there are conformance cases")
	for case: Dictionary in cases:
		var document: Dictionary = base.duplicate(true)
		var edits: Array = case["edits"]
		for edit: Dictionary in edits:
			_apply(document, edit)
		var found: Array[Dictionary] = MediaThemeValidator.validate(document)
		_expect(
			JSON.stringify(found, "", true) == JSON.stringify(case["issues"], "", true),
			"%s: found %s" % [case["name"], found]
		)
	print("Ran %d conformance cases" % cases.size())


func _check_themes() -> void:
	for id: String in ["stadia", "column", "xbox-series-style", "switch-style",
			"big-picture-style"]:
		var issues: Array[Dictionary] = MediaThemeValidator.validate(
			_read("themes/%s.theme.json" % id)
		)
		_expect(issues.is_empty(), "%s has issues: %s" % [id, issues])


## Each set that a theme can name has every sound.
func _check_sounds() -> void:
	var sets: Array = MediaThemeCatalog.DATA["enums"]["sounds"]
	for collection: String in sets.filter(func(name_of: String) -> bool: return name_of != "none"):
		var sounds: ThemeSounds = ThemeSounds.new()
		sounds.use(collection, "")
		for sound: String in ThemeSounds.ALL:
			_expect(sounds.stream_of(sound) != null, "%s has the sound %s" % [collection, sound])
		sounds.volume = "off"
		_expect(sounds.stream_of("ok") == null, "%s can be silent" % collection)
		sounds.free()


func _check_navigation() -> void:
	var cases: Array = _read("fixtures/conformance/navigation-cases.json")["cases"]
	_expect(cases.size() > 0, "there are navigation cases")
	for case: Dictionary in cases:
		var theme: Dictionary = _read(str(case["theme"]))
		for edit: Dictionary in case.get("edits", []):
			_apply(theme, edit)
		var library: MediaLibraryView = MediaLibraryView.new(_read(str(case["projection"])))
		var navigator: MediaNavigator = MediaNavigator.new(theme, library)
		var trace: Array[String] = []
		var requests: Array[Dictionary] = []
		for input: String in case["inputs"]:
			requests.append_array(navigator.press(input))
			var place: String = "%s/%s" % [navigator.screen, navigator.focus]
			trace.append(("%s %s" % [place, navigator.focused_key()]).strip_edges())
		_expect(trace == Array(case["trace"], TYPE_STRING, "", null), "%s: %s" % [case["name"], trace])
		_expect(
			JSON.stringify(requests, "", true) == JSON.stringify(case["requests"], "", true),
			"%s: requested %s" % [case["name"], requests]
		)
	print("Ran %d navigation cases" % cases.size())


## Themes and previews only ever see made-up data. Nothing that draws them may reach a network,
## another program or the authoring service.
func _check_isolation() -> void:
	var banned: RegEx = RegEx.create_from_string(
		"HTTP|StreamPeer|PacketPeer|WebSocket|TCPServer|UDPServer|Multiplayer|IP\\.|"
		+ "OS\\.(execute|create_|shell_|kill)|StudioClient|studio\\.endpoint"
	)
	for directory: String in ["res://addons/media_ui", "res://preview"]:
		for file: String in DirAccess.get_files_at(directory):
			if file.ends_with(".gd"):
				var source: String = FileAccess.get_file_as_string(directory.path_join(file))
				var found: RegExMatch = banned.search(source)
				_expect(found == null, "%s stays isolated" % file)


func _check_projection(id: String, count: int) -> void:
	var projection: Dictionary = _read("fixtures/projections/%s.json" % id)
	var cards: Array = projection["cards"]
	var details: Dictionary = projection["details"]
	var histories: Dictionary = projection["histories"]
	var recent: Array = projection["recent"]
	_expect(cards.size() == count, "%s has %d cards" % [id, count])
	for card: Dictionary in cards:
		_expect(details.has(card["id"]), "%s: %s has details" % [id, card["id"]])
		var history: Variant = card["historyId"]
		_expect(history == null or histories.has(history), "%s: history %s" % [id, history])
	for work: String in recent:
		_expect(details.has(work), "%s: recent %s exists" % [id, work])
	var selection: Variant = projection["selection"]
	_expect((selection == null) == cards.is_empty(), "%s: selection %s" % [id, selection])


func _apply(document: Dictionary, edit: Dictionary) -> void:
	var path: String = edit["path"]
	var parts: PackedStringArray = path.trim_prefix("/").split("/")
	var target: Variant = document
	for part: String in parts.slice(0, -1):
		if target is Array:
			var items: Array = target
			target = items[part.to_int()]
		else:
			var map: Dictionary = target
			target = map[part]
	var parent: Dictionary = target
	var key: String = parts[-1].replace("~1", "/").replace("~0", "~")
	if edit["op"] == "remove":
		_expect(parent.erase(key), "%s exists before removal" % path)
	else:
		parent[key] = edit["value"]


## Shared files live beside the Godot project, so tests run from a source checkout.
func _read(path: String) -> Dictionary:
	var root: String = ProjectSettings.globalize_path("res://").path_join("..")
	var text: String = FileAccess.get_file_as_string(root.path_join(path))
	var value: Variant = JSON.parse_string(text)
	if value is Dictionary:
		return value
	_expect(false, "%s is a JSON object" % path)
	return {}


func _expect(condition: bool, message: String) -> void:
	if not condition:
		_failures += 1
		printerr("FAILED ", message)
