extends SceneTree
## Drives the drawn themes with random remote input and checks that they follow the navigator.
## Run: godot --headless --path godot --script res://tests/run_views.gd

const PRESSES: int = 2000
const TIME_LIMIT: float = 60.0
const INPUTS: Array[String] = [
	"up", "down", "left", "right", "up", "down", "left", "right", "ok", "ok", "back", "play"
]

var _failures: int = 0


func _initialize() -> void:
	# A script error stops the checks without ending the program.
	create_timer(TIME_LIMIT).timeout.connect(quit.bind(1))
	await process_frame
	for theme: String in ["stadia", "column"]:
		for library: String in ["mixed", "empty"]:
			await _walk(theme, library)
	await _check_paging()
	_check_issues()
	_check_contrast()
	if _failures == 0:
		print("All view checks passed")
	quit(1 if _failures > 0 else 0)


func _walk(theme: String, library: String) -> void:
	var view: MediaThemeView = MediaThemeView.new()
	root.add_child(view)
	var projection: Dictionary = _read("fixtures/projections/%s.json" % library)
	var issues: Array[Dictionary] = view.open(_read("themes/%s.theme.json" % theme), projection)
	_expect(issues.is_empty(), "%s opens: %s" % [theme, issues])
	var random: RandomNumberGenerator = RandomNumberGenerator.new()
	random.seed = 7
	var visited: Dictionary[String, bool] = {}
	for press: int in PRESSES:
		var input: String = INPUTS[random.randi_range(0, INPUTS.size() - 1)]
		view.press(input)
		var navigator: MediaNavigator = view.navigator
		visited[navigator.screen] = true
		var where: String = "%s/%s after %d presses" % [navigator.screen, navigator.focus, press + 1]
		var owner: Control = root.gui_get_focus_owner()
		_expect(owner != null and owner.name == navigator.focus, "focus follows to %s" % where)
		_expect(not navigator.is_disabled(navigator.focus), "%s is usable" % where)
		if owner != null:
			_expect(not owner.accessibility_name.is_empty(), "%s has a spoken name" % where)
		if press % 40 == 0:
			await process_frame
	var expected: int = 6 if library == "mixed" else 3
	_expect(visited.size() >= expected, "%s with %s reached %s" % [theme, library, visited.keys()])
	view.free()
	print("Walked %s with the %s library" % [theme, library])


func _check_paging() -> void:
	var projection: Dictionary = _read("fixtures/projections/mixed.json")
	var event: Dictionary = projection["histories"]["steel-story"]["chapters"][0]["events"][0]
	event["body"] = "A long paragraph about doors and windows. ".repeat(120)
	var view: MediaThemeView = MediaThemeView.new()
	root.add_child(view)
	view.open(_read("themes/stadia.theme.json"), projection)
	for input: String in ["down", "ok", "down", "ok"]:
		view.press(input)
	var pages: int = view.navigator.reader_pages["reader"]
	_expect(pages > 0, "long text has more than one page")
	for page: int in pages:
		view.press("down")
		_expect(view.navigator.focus == "reader", "page %d stays in the reader" % (page + 1))
	view.press("down")
	_expect(view.navigator.focus == "sources", "the last page leads out of the reader")
	await process_frame
	view.free()


func _check_issues() -> void:
	var projection: Dictionary = _read("fixtures/projections/mixed.json")
	var theme: Dictionary = _read("themes/stadia.theme.json")
	var view: MediaThemeView = MediaThemeView.new()
	root.add_child(view)
	var nodes: Array = theme["screens"][0]["nodes"]
	var play: Dictionary = {}
	for node: Dictionary in nodes:
		if node["id"] == "play":
			play = node
	play["nav"]["down"] = "missing"
	_expect(not view.open(theme, projection).is_empty(), "a broken link is reported")
	_expect(view.navigator == null, "a theme with an error does not open")
	play["nav"]["down"] = "shelf"
	var stray: Dictionary = play.duplicate(true)
	stray["id"] = "stray"
	nodes.append(stray)
	var issues: Array[Dictionary] = view.open(theme, projection)
	_expect(issues.size() == 1 and issues[0]["severity"] == "warning", "a stray control warns")
	_expect(view.navigator != null, "a theme with only a warning opens")
	view.free()


func _check_contrast() -> void:
	for color: String in ["#E53935", "#FFFFFF", "#FFEB3B", "#121212"]:
		var readable: Color = MediaThemeStyle.readable(Color(color))
		var contrast: float = MediaThemeStyle.contrast_with_white(readable)
		_expect(contrast >= MediaThemeStyle.MIN_CONTRAST, "%s is readable" % color)


func _read(path: String) -> Dictionary:
	var source: String = ProjectSettings.globalize_path("res://").path_join("..").path_join(path)
	return JSON.parse_string(FileAccess.get_file_as_string(source))


func _expect(condition: bool, message: String) -> void:
	if not condition:
		_failures += 1
		printerr("FAILED ", message)
