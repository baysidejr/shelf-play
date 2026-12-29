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
	for theme: String in ["stadia", "column", "xbox-series-style", "switch-style",
			"big-picture-style"]:
		for library: String in ["mixed", "empty"]:
			await _walk(theme, library)
	await _check_paging()
	_check_long_shelves()
	_check_place()
	_check_found_picture()
	_check_remote()
	_check_late_pictures()
	await _check_unreadable_pictures()
	await _check_packages()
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
			_expect(owner.z_index == 0, "%s stays under sheets and other pages" % where)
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


## 3,000 titles: every third is a film, and every other one is installed.
func _check_long_shelves() -> void:
	var cards: Array = []
	for number: int in 3000:
		cards.append({"id": "w%d" % number, "kind": "movie" if number % 3 == 0 else "game",
			"title": "Title %d" % number, "providers": ["gog", "steam"].slice(number % 2),
			"available": number % 2 == 0, "artId": null, "historyId": null})
	var shelves: MediaCards = MediaCards.new(cards.slice(0, 10))
	shelves.add(cards)
	_expect(shelves.size() == 3000, "a title that comes twice is there once")
	var library: MediaLibraryView = MediaLibraryView.new({"cards": shelves, "recent": ["w7", "w1"],
		"selection": "w7", "details": {}, "histories": {}, "devices": {}})
	var games: MediaItems = library.items("library.games", "", "")
	_expect(games.size() == 2000 and games.at(1999)["title"] == "Title 2999", "all games")
	_expect(games.find("w2") == 1 and games.key(1) == "w2", "a game knows its place")
	_expect(games.find("w3") == -1 and games.find("gone") == -1, "a film has none among games")
	_expect(library.items("library.games", "", "", "installed").size() == 1000, "installed ones")
	_expect(library.items("library.games", "", "", "gog").size() == 1000, "those from GOG")
	_expect(library.items("library.games", "", "", "physical").is_empty(), "none on discs")
	var recent: MediaItems = library.items("library.recent", "", "")
	_expect(recent.key(0) == "w7" and recent.find("w1") == 1, "recent ones keep their order")


## AC-23: a history opens where the viewer left off, and says so when that event is gone.
func _check_remote() -> void:
	var key: InputEventKey = InputEventKey.new()
	key.keycode = KEY_DOWN
	key.pressed = true
	var button: InputEventJoypadButton = InputEventJoypadButton.new()
	button.button_index = JOY_BUTTON_DPAD_DOWN
	button.pressed = true
	var heard: Array[String] = []
	for press: Array in [[key, 1000], [button, 1020], [key, 1040], [button, 1200], [key, 1300]]:
		var event: InputEvent = press[0]
		var now: int = press[1]
		heard.append(MediaRemoteInput.read(event, now))
	_expect(heard == (["down", "", "down", "down", "down"] as Array[String]),
		"one press counts once: %s" % [heard])
	heard.clear()
	for tilt: float in [0.3, 0.7, 0.9, 0.5, 0.65, 0.1, -0.8, 0.0]:
		var stick: InputEventJoypadMotion = InputEventJoypadMotion.new()
		stick.axis = JOY_AXIS_LEFT_X
		stick.axis_value = tilt
		heard.append(MediaRemoteInput.read(stick))
	_expect(heard == (["", "right", "", "", "", "", "left", ""] as Array[String]),
		"one tilt of the stick counts once: %s" % [heard])


func _check_place() -> void:
	for replaced: bool in [false, true]:
		var projection: Dictionary = _read("fixtures/projections/mixed.json")
		projection["histories"]["steel-story"]["place"] = {
			"eventId": "frozen-saves", "replaced": replaced, "read": 2.0
		}
		var view: MediaThemeView = MediaThemeView.new()
		root.add_child(view)
		view.open(_read("themes/stadia.theme.json"), projection)
		var line: String = view.navigator.library.text("selection.story", "steel-sky", "")
		_expect(line.begins_with("2 of 9 read"), "the game says how far they are: " + line)
		var asked: Array[String] = []
		view.requested.connect(func(request: Dictionary) -> void: asked.append(request["action"]))
		for input: String in ["right", "down", "ok"]:
			view.press(input)
		_expect(view.navigator.screen == "history", "the history opens")
		_expect(view.navigator.event == "frozen-saves", "at the saved event")
		var expected: Array[String] = []
		if replaced:
			expected.append("explain_place")
		_expect(asked == expected, "it explains only a replacement: %s" % [asked])
		view.press("back")
		view.press("ok")
		_expect(asked == expected, "and only once")
		view.free()


## A picture that was found for an event stands there with its credit, and is no part of the event.
func _check_found_picture() -> void:
	var projection: Dictionary = _read("fixtures/projections/mixed.json")
	var credit: String = "Picture: news.example"
	projection["histories"]["steel-story"]["pictures"] = {
		"frozen-saves": {"assetId": "orbit-art", "credit": credit}}
	var library: MediaLibraryView = MediaLibraryView.new(projection)
	_expect(library.found_picture("steel-sky", "frozen-saves")["credit"] == credit, "it has a credit")
	_expect(library.found_picture("steel-sky", "gone").is_empty(), "others have none")
	var shown: MediaItems = library.items("event.artifacts", "steel-sky", "frozen-saves")
	var last: Dictionary = shown.at(shown.size() - 1)
	_expect(last["art"] == "orbit-art" and last["title"] == credit, "it hangs in the gallery")
	_expect(library.items("event.artifacts", "harbor", "frozen-saves").size() == shown.size() - 1,
		"and only in the history that it was found for")


## Holds every picture until the test hands it over.
class SlowArt:
	extends MediaArtCache
	var held: Array[Dictionary] = []

	func _start(request: Dictionary) -> void:
		held.append(request)
		# Let the next request start, as if there were several loaders.
		_loading = ""


## Pictures that arrive in the wrong order never end up under another title.
func _check_late_pictures() -> void:
	var view: MediaThemeView = MediaThemeView.new()
	var art: SlowArt = SlowArt.new([], [])
	view.art = art
	root.add_child(view)
	view.open(_read("themes/stadia.theme.json"), _read("fixtures/projections/mixed.json"), true)
	var asked: Array[Dictionary] = []
	view.requested.connect(func(request: Dictionary) -> void: asked.append(request))
	var backdrop: MediaLayerView = view.get_node("art")
	view.press("down")
	for input: String in ["", "right", "right"]:
		if not input.is_empty():
			view.press(input)
		# Headless runs never draw, so ask the way drawing does.
		backdrop.current_picture()
	var picture: Image = Image.create(8, 8, false, Image.FORMAT_RGBA8)
	var held: Array[Dictionary] = art.held.duplicate()
	held.reverse()
	_expect(held.size() >= 3, "each work asks for its picture: %d" % held.size())
	for request: Dictionary in held:
		art._finish(str(request["key"]), picture)
		var shown: String = backdrop.shown_picture()
		_expect(shown in ["", "library/lantern-art"], "only the last work shows: %s" % shown)
	_expect(backdrop.shown_picture() == "library/lantern-art", "its picture arrives")
	view.press("play")
	_expect(asked[0]["workId"] == "lantern", "Play means the work on screen")
	view.free()


## A missing or broken picture is asked for once, and leaves the neutral surface.
func _check_unreadable_pictures() -> void:
	var directory: String = OS.get_user_data_dir().path_join("unreadable-pictures")
	DirAccess.make_dir_recursive_absolute(directory)
	var broken: FileAccess = FileAccess.open(directory.path_join("broken.png"), FileAccess.WRITE)
	broken.store_string("not a picture")
	broken.close()
	var good: Image = Image.create(64, 40, false, Image.FORMAT_RGBA8)
	good.save_png(directory.path_join("good.png"))
	var art: MediaArtCache = MediaArtCache.new([directory], [])
	for id: String in ["missing", "broken", "good"]:
		_expect(art.picture(MediaArtCache.THEME, id, Vector2i(32, 16)) == null, "%s waits" % id)
	while art.is_busy():
		await process_frame
	for id: String in ["missing", "broken"]:
		_expect(art.picture(MediaArtCache.THEME, id, Vector2i(32, 16)) == null, "%s stays empty" % id)
	_expect(not art.is_busy(), "unreadable pictures are not loaded again")
	var texture: Texture2D = art.picture(MediaArtCache.THEME, "good", Vector2i(32, 16))
	_expect(texture != null and texture.get_size() == Vector2(32, 16), "a good one is cropped")
	# A cover keeps its shape, and its own colors fill the rest of the box.
	var tall: Image = Image.create(60, 90, false, Image.FORMAT_RGBA8)
	tall.save_png(directory.path_join("tall.png"))
	for is_whole: bool in [true, false]:
		art.picture(MediaArtCache.THEME, "tall", Vector2i(80, 45), is_whole)
		while art.is_busy():
			await process_frame
		var cover: Texture2D = art.picture(MediaArtCache.THEME, "tall", Vector2i(80, 45), is_whole)
		_expect(cover.get_size() == Vector2(30, 45), "a cover in a wide box stays whole")
		_expect(cover.has_meta(MediaArtCache.SOFT), "it brings the colors around it")
		_expect(not MediaThemeStyle.has_shape(cover, Vector2(80, 45)), "it does not fill the box")
		_expect(MediaThemeStyle.has_shape(cover, Vector2(342, 482)), "the covers of all stores fit")
	for name: String in ["broken.png", "good.png", "tall.png"]:
		DirAccess.remove_absolute(directory.path_join(name))
	DirAccess.remove_absolute(directory)


## An unpacked theme with its own picture, and then the same directory without a theme.
func _check_packages() -> void:
	var directory: String = OS.get_user_data_dir().path_join("package")
	DirAccess.make_dir_recursive_absolute(directory.path_join("assets"))
	var theme: Dictionary = _read("themes/stadia.theme.json")
	for node: Dictionary in theme["screens"][0]["nodes"]:
		if node["id"] == "art":
			node.erase("bind")
			node["assetId"] = "box"
	var file: FileAccess = FileAccess.open(directory.path_join("theme.json"), FileAccess.WRITE)
	file.store_string(JSON.stringify(theme))
	file.close()
	var picture: Image = Image.create(8, 8, false, Image.FORMAT_RGBA8)
	picture.save_png(directory.path_join("assets/box.png"))

	var scene: PackedScene = load("res://tv/main.tscn")
	var tv: Control = scene.instantiate()
	root.add_child(tv)
	tv.call("show_theme", {"package": directory} as Dictionary[String, String])
	var view: MediaThemeView = tv.get_node("ThemeView")
	var art: MediaLayerView = view.get_node("art")
	art.current_picture()
	while view.art.is_busy():
		await process_frame
	_expect(art.shown_picture() == "theme/box", "a package brings its own pictures")

	var file_path: String = directory.path_join("theme.json")
	DirAccess.rename_absolute(file_path, file_path + ".gone")
	tv.call("show_theme", {"package": directory} as Dictionary[String, String])
	_expect(not view.visible, "a broken theme is not shown")
	var recovery: RecoveryScreen = tv.get_child(-1)
	await process_frame
	var again: Button = root.gui_get_focus_owner()
	_expect(again != null and recovery.is_ancestor_of(again), "recovery works with a remote")
	again.pressed.emit()
	await process_frame
	recovery = tv.get_child(-1)
	_expect(recovery != null and not view.visible, "it stays while the theme is broken")
	DirAccess.rename_absolute(file_path + ".gone", file_path)
	(recovery.find_children("*", "Button", true, false)[0] as Button).pressed.emit()
	await process_frame
	_expect(view.visible and tv.get_child(-1) is not RecoveryScreen, "trying again can succeed")
	tv.free()
	DirAccess.remove_absolute(file_path)
	DirAccess.remove_absolute(directory.path_join("assets/box.png"))
	DirAccess.remove_absolute(directory.path_join("assets"))
	DirAccess.remove_absolute(directory)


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
		var contrast: float = MediaThemeStyle.contrast(readable, Color.WHITE)
		_expect(contrast >= MediaThemeStyle.MIN_CONTRAST, "%s is readable" % color)


func _read(path: String) -> Dictionary:
	var source: String = ProjectSettings.globalize_path("res://").path_join("..").path_join(path)
	return JSON.parse_string(FileAccess.get_file_as_string(source))


func _expect(condition: bool, message: String) -> void:
	if not condition:
		_failures += 1
		printerr("FAILED ", message)
