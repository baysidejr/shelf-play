extends SceneTree
## Builds Stadia's six screens in Theme Studio from a blank page, using its
## pointer and fields, and checks that they match the example. A second client edits the same theme,
## and the finished theme runs from Home to an event and back.
## Run: godot --headless --path godot --script res://tests/run_studio.gd
## Needs a build of studio-core. Add `-- <png>` with a renderer to save pictures along the way.

const TIME_LIMIT: float = 60.0

var _failures: int = 0
var _studio: Studio = Studio.new()
var _other: StudioClient = StudioClient.new()


func _initialize() -> void:
	# A script error stops the checks without ending the program.
	create_timer(TIME_LIMIT).timeout.connect(quit.bind(1))
	root.content_scale_mode = Window.CONTENT_SCALE_MODE_DISABLED
	root.size = Vector2i(1600, 900)
	root.add_child(_studio)
	root.add_child(_other)
	# A headless window ignores its size, so the studio does not follow it.
	_studio.size = Vector2(1600.0, 900.0)
	await process_frame
	var workspace: String = OS.get_temp_dir().path_join(
		"shelf-play-studio-%d" % OS.get_process_id()
	)
	await _studio.start(workspace)
	await _studio.create_project("stadia")
	_expect(_studio.project != null, "a project opens")
	await _check_blank_page()
	await _build("home")
	_check_order()
	await _settle()
	await _check_undo()
	await _check_second_writer(workspace)
	var screens: Array = _example()["screens"]
	for screen: Dictionary in screens.slice(1):
		_studio.add_screen(str(screen["id"]))
		await _settle()
		await _build(str(screen["id"]))
	await _check_trial()
	await _check_group()
	await _check_motion()
	await _check_picture()
	await _check_export()
	await _check_screen_names()
	await _check_copy()
	await _other.close()
	await _studio.client.close()
	if _failures == 0:
		print("All studio checks passed")
	quit(1 if _failures > 0 else 0)


func _check_blank_page() -> void:
	_expect(_nodes().is_empty(), "the page starts blank")
	_expect(_studio.project.head == 0, "a blank page is not saved")
	_studio.add_node("image")
	await _settle()
	_expect(_studio.project.head == 0, "artwork alone cannot take focus, so it waits")
	await _studio.project.undo()
	_expect(_nodes().is_empty(), "undo works before the first save")


## Controls are placed in the example's order, front last.
func _build(screen: String) -> void:
	var goal: Dictionary = StudioMerge.find(_example()["screens"], screen)
	for wanted: Dictionary in goal["nodes"]:
		var id: String = wanted["id"]
		_studio.add_node(str(wanted["kind"]))
		await _settle()
		_edit_line("id", id)
		_fill_in(wanted)
		await _settle()
	# The links come last, because both ends must exist.
	for wanted: Dictionary in goal["nodes"]:
		var id: String = wanted["id"]
		var nav: Dictionary = wanted.get("nav", {})
		for direction: String in nav:
			await _drag_link(id, direction, str(nav[direction]))
	_studio.select(str(goal["initial"]))
	_check("initial").button_pressed = true
	await _settle()
	await _picture(screen)
	var built: Dictionary = _screen()
	for node: Dictionary in goal["nodes"]:
		var made: Variant = StudioMerge.find(built["nodes"], str(node["id"]))
		_expect(made == node, "%s matches the example:\n  %s\n  %s" % [node["id"], made, node])
	_expect(built == goal, "%s matches the example" % screen)
	_expect(_studio.project.issues.is_empty(), "%s has no problems" % screen)
	_expect(_studio.project.is_saved(), "%s is saved" % screen)
	print("Built %s by revision %d" % [screen, _studio.project.head])


## Sets every property through the inspector.
func _fill_in(wanted: Dictionary) -> void:
	var inspector: StudioInspector = _studio.inspector
	for key: String in wanted:
		var value: Variant = wanted[key]
		match key:
			"id", "kind", "nav":
				pass
			"rect":
				# Size first, so that the position is never limited by the old size.
				for index: int in [2, 3, 0, 1]:
					_spin("rect/%d" % index).value = value[index]
			"items":
				var items: Array = value
				for index: int in items.size():
					if index > 0:
						_button("items/add").pressed.emit()
					_edit_line("items/%d/label" % index, str(items[index]["label"]))
					_choose("items/%d/destination" % index, str(items[index]["destination"]))
			"label", "accessibleName":
				_edit_line(key, value)
			"fontSize", "radius", "opacity", "columns", "gap":
				if inspector.editor(key) is Button:
					_button(key).pressed.emit()
				_spin(key).value = value
			"updateSelection", "filterHeader":
				_check(key).button_pressed = value
			"fill":
				var picker: ColorPickerButton = inspector.editor(key)
				picker.color = Color(str(value))
				picker.popup_closed.emit()
			_:
				_choose(key, value)
	# Starting points can carry properties that the example does not use.
	for key: String in _node(_studio.selected):
		if not wanted.has(key):
			_expect(key == "nav", "%s has no leftover %s" % [wanted["id"], key])


func _check_order() -> void:
	_studio.reorder("play", -1)
	_expect(StudioMerge.ids(_screen()["nodes"]).find("play") == 2, "play moves back")
	_studio.reorder("play", 1)


func _check_undo() -> void:
	var canvas: StudioCanvas = _studio.canvas
	var before: Dictionary = _studio.project.document
	_studio.select("play")
	var center: Vector2 = canvas.to_screen(Vector2(728.0, 534.0))
	await _drag(center, center + canvas.to_screen(Vector2(84.0, 0.0)) - canvas.to_screen(Vector2.ZERO))
	_expect(_node("play")["rect"] == [752, 472, 120, 120], "dragging snaps: %s" % [_node("play")])
	await _drag(
		canvas.resize_handle(Vector2.ONE),
		canvas.resize_handle(Vector2.ONE) + Vector2(40.0, 40.0)
	)
	var rect: Array = _node("play")["rect"]
	_expect(rect[2] > 120 and rect[2] % 8 == 0, "the corner resizes: %s" % [rect])
	_expect(rect.slice(0, 2) == [752, 472], "resizing keeps the other corner")
	await _studio.project.undo()
	await _studio.project.undo()
	_expect(_studio.project.document == before, "two undos restore the page")
	await _studio.project.redo()
	_expect(_node("play")["rect"] == [752, 472, 120, 120], "redo brings back the move")
	await _studio.project.undo()


func _check_second_writer(workspace: String) -> void:
	_expect((await _other.open(workspace)).is_empty(), "a second client connects")
	var project: StudioProject = _studio.project
	var title: Dictionary = _node("title").duplicate(true)
	title["fontSize"] = 44
	var reply: Dictionary = await _other_put(title)
	_expect(reply["ok"], "the second client saves: %s" % [reply])
	# This edit is made before Studio has heard about the other one.
	_studio.link("all", "right", "story")
	await _settle()
	await _until(func() -> bool: return _node("title")["fontSize"] == 44)
	_expect(_node("title")["fontSize"] == 44, "the other edit appears")
	_expect(_node("all")["nav"]["right"] == "story", "this edit survives")
	_expect(project.is_saved(), "both are saved")

	var asked: Array[Array] = []
	project.conflicted.disconnect(_studio._ask_about_conflict)
	project.conflicted.connect(func(paths: Array[String]) -> void:
		asked.append(paths)
		project.settle.call_deferred(true))
	title["fontSize"] = 50
	await _other_put(title)
	_studio.select("title")
	_spin("fontSize").value = 60
	await _settle()
	await _until(func() -> bool: return not asked.is_empty() and project.is_saved())
	_expect(asked == [["home/title/@fontSize"]], "the same setting asks first: %s" % [asked])
	_expect(_node("title")["fontSize"] == 60, "the designer's choice is kept")


func _check_trial() -> void:
	_studio.try_it()
	await process_frame
	await _picture("trial")
	var trial: MediaThemeView = _studio._trial
	var asked: Array[String] = []
	trial.requested.connect(func(request: Dictionary) -> void: asked.append(request["action"]))
	# Open a card, then its third highlight, press Play there and go back.
	for input: String in ["down", "ok", "down", "right", "right", "ok"]:
		trial.press(input)
	_expect(trial.navigator.screen == "event", "a highlight opens its event")
	_expect(trial.navigator.event == "freeware", "it is the chosen event")
	await _picture("trial-event")
	for input: String in ["down", "ok"]:
		trial.press(input)
	_expect(asked == ["play_event"], "Play is only recorded: %s" % [asked])
	for input: String in ["back", "back"]:
		trial.press(input)
	var nav: MediaNavigator = trial.navigator
	var place: Array[String] = [nav.screen, nav.focus, nav.focused_key()]
	_expect(place == ["home", "shelf", "steel-sky"], "Back returns to the same card: %s" % [place])
	_studio.stop_trying()


func _check_group() -> void:
	_studio.show_screen("home")
	# The trial leaves at the end of the frame.
	await process_frame
	var before: Dictionary = _studio.project.document
	var canvas: StudioCanvas = _studio.canvas
	_studio.select("next")
	await _shift_click("story")
	await _shift_click("disc")
	_expect(_studio.selection() == ["next", "story", "disc"], "shift picks several")
	_expect(_studio.selected == "disc", "the last one picked leads")
	var from: Vector2 = canvas.to_screen(Vector2(1600.0, 260.0))
	await _drag(from, from + canvas.to_screen(Vector2(-160.0, 0.0)) - canvas.to_screen(Vector2.ZERO))
	for id: String in ["next", "story", "disc"]:
		_expect(_node(id)["rect"][0] == 1248, "%s moves along: %s" % [id, _node(id)["rect"]])
	await _studio.project.undo()
	_expect(_studio.project.document == before, "one undo brings the group back")

	_studio.edit(func(document: Dictionary) -> void:
		var nodes: Array = document["screens"][0]["nodes"]
		StudioMerge.find(nodes, "next")["rect"] = [1300, 152, 400, 208]
		StudioMerge.find(nodes, "story")["rect"] = [1408, 390, 432, 192])
	await _settle()
	_button("arrange/right").pressed.emit()
	await _settle()
	_expect(_node("next")["rect"] == [1440, 152, 400, 208], "right edges meet")
	_button("arrange/down").pressed.emit()
	await _settle()
	_expect(_node("story")["rect"][1] == 384, "gaps are equal: %s" % [_node("story")["rect"]])
	await _picture("group")
	for step: int in 3:
		await _studio.project.undo()
	_expect(_studio.project.document == before, "arranging can be undone")
	await _shift_click("story")
	_expect(_studio.selection() == ["next", "disc"], "shift takes one out again")
	_click(canvas.global_position + canvas.to_screen(Vector2(1600.0, 260.0)), true)
	_click(canvas.global_position + canvas.to_screen(Vector2(1600.0, 260.0)), false)
	_expect(_studio.selection() == ["next"], "a plain click picks one")


func _check_motion() -> void:
	_studio.select("play")
	_expect(_studio._motion.editable, "a control that takes focus has a motion slider")
	_studio._motion.value = 60.0
	await process_frame
	await process_frame
	var amount: float = _studio.canvas._views["play"].focus_amount
	_expect(amount > 0.0 and amount < 1.0, "the slider stops partway: %f" % amount)
	await _picture("motion")
	_studio.select("title")
	_expect(not _studio._motion.editable, "text has no focus motion")


func _check_picture() -> void:
	_studio.select("art")
	var root_path: String = ProjectSettings.globalize_path("res://").path_join("..")
	await _studio.add_picture(root_path.path_join("fixtures/art/orbit-art.webp"))
	await _settle()
	_expect(_node("art").get("assetId") == "orbit-art", "the new picture is used")
	_expect(not _node("art").has("bind"), "it replaces the binding")
	while _studio.canvas.art.is_busy():
		await process_frame
	await _picture("picture")
	var reply: Dictionary = await _studio.client.run("studio_validate", {
		"projectId": "stadia", "revision": _studio.project.head, "fixture": "mixed"
	})
	_expect(reply["valid"], "the service approves it: %s" % [reply["issues"]])
	await _studio.project.undo()
	_expect(_node("art").has("bind"), "undo brings the binding back")


func _check_export() -> void:
	_studio.select("art")
	_studio._set_on_node("art", ["assetId"], "orbit-art")
	await _settle()
	var path: String = await _studio.export_package()
	_expect(path.get_file() == "stadia-%d.mctheme" % _studio.project.head, "it is named: " + path)
	var package: ZIPReader = ZIPReader.new()
	_expect(package.open(path) == OK, "Godot can open the package")
	_expect(package.get_files() == PackedStringArray(
		["manifest.json", "assets/orbit-art.webp", "theme.json"]), "it holds only what is used")
	var packed: Dictionary = JSON.parse_string(package.read_file("theme.json").get_string_from_utf8())
	# Parsing turns every number into a float, so do that to both.
	var saved: Dictionary = JSON.parse_string(JSON.stringify(_studio.project.document))
	_expect(packed == saved, "it holds the saved theme")
	package.close()
	await _studio.project.undo()


func _check_screen_names() -> void:
	_studio.rename_screen("games")
	_expect(_studio.screen == "home", "a taken name is refused")
	_studio.rename_screen("lobby")
	await _settle()
	_expect(_studio.project.is_saved(), "the renamed screen is saved")
	_expect(_studio.project.document["entry"] == "lobby", "the theme still starts there")
	await _studio.project.undo()
	_expect(_studio.project.document["entry"] == "home", "undo restores the name")


func _check_copy() -> void:
	var original: Dictionary = _studio.project.document
	await _studio.copy_project("stadia-two")
	var copied: Dictionary = _studio.project.document
	_expect(_studio.project.id == "stadia-two", "the copy opens")
	_expect(copied["screens"] == original["screens"], "the copy has the same screens")
	_expect(copied["id"] == "stadia-two", "the copy has its own ID")


func _shift_click(id: String) -> void:
	var rect: Array = _node(id)["rect"]
	var center: Vector2 = Vector2(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0)
	var point: Vector2 = _studio.canvas.global_position + _studio.canvas.to_screen(center)
	_click(point, true, true)
	_click(point, false, true)
	await process_frame


func _other_put(node: Dictionary) -> Dictionary:
	return await _other.run("studio_apply", {
		"projectId": "stadia",
		"baseRevision": _studio.project.head,
		"operationId": StudioProject._operation(),
		"changes": [{"op": "put_node", "screenId": "home", "node": node}],
	})


func _drag_link(from: String, direction: String, to: String) -> void:
	_studio.select(from)
	var canvas: StudioCanvas = _studio.canvas
	var rect: Array = _node(to)["rect"]
	# Near the left edge, away from controls that sit on top of the target.
	var target: Vector2 = Vector2(rect[0] + 12.0, rect[1] + rect[3] - 12.0)
	if to == "play":
		target = Vector2(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0)
	await _drag(canvas.link_nub(direction), canvas.to_screen(target))
	var nav: Dictionary = _node(from).get("nav", {})
	var made: String = nav.get(direction, "")
	_expect(made == to, "%s %s goes to %s, not %s" % [from, direction, to, made])


func _drag(from: Vector2, to: Vector2) -> void:
	var origin: Vector2 = _studio.canvas.global_position
	_click(origin + from, true)
	for step: int in 4:
		var motion: InputEventMouseMotion = InputEventMouseMotion.new()
		motion.position = origin + from.lerp(to, (step + 1) / 4.0)
		motion.button_mask = MOUSE_BUTTON_MASK_LEFT
		root.push_input(motion, true)
	_click(origin + to, false)
	await _settle()


func _click(point: Vector2, pressed: bool, shift: bool = false) -> void:
	var click: InputEventMouseButton = InputEventMouseButton.new()
	click.button_index = MOUSE_BUTTON_LEFT
	click.position = point
	click.pressed = pressed
	click.shift_pressed = shift
	root.push_input(click, true)


func _settle() -> void:
	await _studio.project._quiet()
	await process_frame


func _until(done: Callable) -> void:
	for attempt: int in 200:
		if done.call():
			return
		await create_timer(0.02).timeout


func _edit_line(path: String, text: String) -> void:
	var line: LineEdit = _studio.inspector.editor(path)
	line.text = text
	line.text_submitted.emit(text)


func _choose(path: String, value: String) -> void:
	var choice: OptionButton = _studio.inspector.editor(path)
	for index: int in choice.item_count:
		if choice.get_item_metadata(index) == value:
			choice.select(index)
			choice.item_selected.emit(index)
			return
	_expect(false, "%s offers %s" % [path, value])


func _button(path: String) -> Button:
	return _studio.inspector.editor(path)


func _spin(path: String) -> SpinBox:
	var control: Control = _studio.inspector.editor(path)
	return control if control is SpinBox else control.get_child(0)


func _check(path: String) -> CheckBox:
	return _studio.inspector.editor(path)


func _nodes() -> Array:
	return _screen()["nodes"]


func _screen() -> Dictionary:
	return StudioMerge.find(_studio.project.document["screens"], _studio.screen)


func _node(id: String) -> Dictionary:
	return StudioMerge.find(_screen()["nodes"], id)


func _example() -> Dictionary:
	var path: String = ProjectSettings.globalize_path("res://").path_join(
		"../themes/stadia.theme.json"
	)
	var theme: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(path))
	for screen: Dictionary in theme["screens"]:
		for node: Dictionary in screen["nodes"]:
			# Studio leaves this out, because off is the default.
			if node.get("updateSelection") == false:
				node.erase("updateSelection")
	return StudioClient.whole_numbers(theme)


func _picture(name_of: String) -> void:
	var arguments: PackedStringArray = OS.get_cmdline_user_args()
	if arguments.is_empty():
		return
	await process_frame
	await RenderingServer.frame_post_draw
	root.get_texture().get_image().save_png("%s-%s.png" % [arguments[0], name_of])


func _expect(condition: bool, message: String) -> void:
	if not condition:
		_failures += 1
		printerr("FAILED ", message)
