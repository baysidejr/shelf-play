@tool
class_name Studio
extends VBoxContainer
## Theme Studio: a page to design on, with a palette, layers, properties and focus links.
## It runs inside the TV app, as an editor main screen or as its own window.

## Samples that look different on screen, with what to call them.
const FIXTURES: Dictionary[String, String] = {
	"mixed": "Sample library", "empty": "Empty library", "no-story": "No history",
	"long-title": "Long title", "large-text": "Large text", "reduced-motion": "Reduced motion",
	"changed-cartridge": "Changed cartridge", "no-edition": "Missing edition",
	"missing-artifact": "Missing image",
}
const NUDGES: Dictionary[Key, Vector2i] = {
	KEY_UP: Vector2i.UP, KEY_DOWN: Vector2i.DOWN,
	KEY_LEFT: Vector2i.LEFT, KEY_RIGHT: Vector2i.RIGHT,
}

var client: StudioClient = StudioClient.new()
var stories: StoryWorkspace
var project: StudioProject
var canvas: StudioCanvas = StudioCanvas.new()
var inspector: StudioInspector = StudioInspector.new()
var screen: String = ""
var selected: String = ""
## Controls selected along with `selected`, which is the last one picked.
var others: Array[String] = []

## Puts a finished package on the TV that this runs on, by its path. Without it, packages are only files.
var _install: Callable
var _fixture: String = "mixed"
var _started: bool = false
var _projects: OptionButton = OptionButton.new()
var _screens: ItemList = ItemList.new()
var _layers: ItemList = ItemList.new()
var _problems: ItemList = ItemList.new()
var _status: Label = Label.new()
var _message: Label = Label.new()
var _undo: Button
var _redo: Button
var _try: Button
var _export: Button
var _motion: HSlider = HSlider.new()
var _copy: Button
var _stage: Control = Control.new()
var _trial: MediaThemeView
var _tabs: TabBar = TabBar.new()
var _theme_page: VBoxContainer = VBoxContainer.new()
var _work_area: HSplitContainer = HSplitContainer.new()
var _welcome: Label = Label.new()


static func default_workspace() -> String:
	return ProjectSettings.globalize_path("user://workspace")


func _init(install: Callable = Callable()) -> void:
	_install = install
	stories = StoryWorkspace.new(client, install)
	add_child(client)
	for title: String in ["Themes", "Stories"]:
		_tabs.add_tab(title)
	_tabs.tab_changed.connect(_show_tab)
	add_child(_tabs)
	for page: Control in [_theme_page, stories]:
		page.size_flags_vertical = Control.SIZE_EXPAND_FILL
		add_child(page)
	stories.hide()
	_build_toolbar()
	for button: Button in [_copy, _undo, _redo, _try, _export]:
		button.disabled = true
	_welcome.text = "Starting…"
	_welcome.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_welcome.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	_welcome.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_theme_page.add_child(_welcome)
	_build_work_area()
	_theme_page.add_child(_work_area)
	_work_area.hide()
	client.connection_lost.connect(
		func() -> void: _say("Lost the authoring service. Your next edit reconnects it.")
	)
	client.changed.connect(_on_any_change)


## Connects to a workspace and opens `first`, if it is still there. Later calls do nothing once it has worked.
func start(workspace: String, first: String = "") -> void:
	if _started:
		return
	_started = true
	var problem: String = await client.open(workspace)
	if not problem.is_empty():
		_started = false
		_welcome.text = problem
		return
	await _list_pictures()
	var projects: Array[Dictionary] = await _list_projects()
	if projects.is_empty():
		_welcome.text = "Choose New to start a theme."
	else:
		var there: bool = projects.any(func(entry: Dictionary) -> bool: return entry["projectId"] == first)
		await open_project(first if there else str(projects[0]["projectId"]))
	await stories.start()


## Starts with a copy of `theme`, or with a blank page.
func create_project(id: String, theme: Dictionary = {}) -> void:
	var reply: Dictionary = await client.run("studio_create", {
		"projectId": id, "kind": "theme", "operationId": "create-" + id.left(57)
	})
	if reply["ok"] and not theme.is_empty():
		var copied: Dictionary = theme.duplicate(true)
		copied["id"] = id
		copied["title"] = id.capitalize()
		reply = await client.run("studio_apply", {
			"projectId": id,
			"baseRevision": 0,
			"operationId": StudioProject._operation(),
			"changes": [{"op": "set_document", "document": copied}],
		})
	if not reply["ok"]:
		_say(reply["message"])
		return
	await open_project(id)


## Copies the open theme into a new project and opens that.
func copy_project(id: String) -> void:
	if not project.is_saved():
		_say("Fix the problems listed below first.")
		return
	await create_project(id, project.document)


## Packs the saved theme into one file and returns its path, or nothing if something is left to fix.
func export_package() -> String:
	if not project.is_saved():
		_say("Fix the problems listed below first.")
		return ""
	_say("Trying every sample library…")
	var reply: Dictionary = await project.export_package()
	_say(reply["message"])
	return reply["path"]


func open_project(id: String) -> void:
	stop_trying()
	if project != null:
		project.close()
	project = StudioProject.new(client, id, "theme")
	project.updated.connect(_refresh)
	project.failed.connect(_say)
	project.conflicted.connect(_ask_about_conflict)
	screen = ""
	selected = ""
	others.clear()
	if await project.load_head():
		_welcome.hide()
		_work_area.show()
		_copy.disabled = false
		_redo.disabled = false
		_try.disabled = false
		_export.disabled = false
		await _list_projects()


## Edits a copy of the document. Returning false from `change` leaves the document alone.
func edit(change: Callable) -> void:
	var next: Dictionary = project.document.duplicate(true)
	if change.call(next) != false:
		_say("")
		project.edit(next)


func select(node_id: String) -> void:
	selected = node_id
	others.clear()
	_refresh()


## Adds a control to the selection, or takes it out.
func toggle(node_id: String) -> void:
	if node_id == selected:
		selected = "" if others.is_empty() else others.pop_back()
	elif others.has(node_id):
		others.erase(node_id)
	else:
		if not selected.is_empty():
			others.append(selected)
		selected = node_id
	_refresh()


func selection() -> Array[String]:
	var all: Array[String] = others.duplicate()
	if not selected.is_empty():
		all.append(selected)
	return all


## Lines the selected controls up, or spaces them out. See `StudioInspector.arranged`.
func arrange(how: String) -> void:
	var rects: Dictionary[String, Array] = {}
	for id: String in selection():
		rects[id] = _node(id)["rect"]
	if how in ["across", "down"]:
		place(StudioKit.spread(rects, 0 if how == "across" else 1))
	else:
		place(StudioKit.aligned(rects, selected, how))


func place(rects: Dictionary[String, Array]) -> void:
	edit(func(document: Dictionary) -> void:
		for id: String in rects:
			StudioMerge.find(_screen_of(document)["nodes"], id)["rect"] = rects[id])


func show_screen(id: String) -> void:
	screen = id
	selected = ""
	others.clear()
	_refresh()


func add_node(kind: String, center: Variant = null) -> void:
	var id: String = StudioKit.free_id(kind, StudioMerge.ids(_screen_of(project.document)["nodes"]))
	var node: Dictionary = StudioKit.new_node(kind, id)
	if center is Vector2:
		var middle: Vector2 = center
		var rect: Array = node["rect"]
		var extent: Vector2 = Vector2(float(rect[2]), float(rect[3]))
		var corner: Vector2 = (middle - extent / 2.0).snappedf(StudioCanvas.GRID)
		corner = corner.clamp(Vector2.ZERO, StudioKit.PAGE - extent)
		rect[0] = int(corner.x)
		rect[1] = int(corner.y)
	selected = id
	others.clear()
	edit(func(document: Dictionary) -> void:
		var target: Dictionary = _screen_of(document)
		target["nodes"].append(node)
		if str(target["initial"]).is_empty() and StudioKit.can_focus(node):
			target["initial"] = id)


func remove_nodes(ids: Array[String]) -> void:
	selected = ""
	others.clear()
	edit(func(document: Dictionary) -> void:
		var target: Dictionary = _screen_of(document)
		var nodes: Array = target["nodes"]
		for id: String in ids:
			nodes.erase(StudioMerge.find(nodes, id))
			_replace_links(nodes, id, "")
		if ids.has(target["initial"]):
			var left: Array = nodes.filter(StudioKit.can_focus)
			target["initial"] = "" if left.is_empty() else left[0]["id"])


## Moves a control one step towards the front (1) or the back (-1).
func reorder(id: String, step: int) -> void:
	edit(func(document: Dictionary) -> bool:
		var nodes: Array = _screen_of(document)["nodes"]
		var from: int = StudioMerge.ids(nodes).find(id)
		var to: int = from + step
		if from < 0 or to < 0 or to >= nodes.size():
			return false
		var node: Dictionary = nodes.pop_at(from)
		nodes.insert(to, node)
		return true)


func link(from: String, direction: String, to: String) -> void:
	_set_on_node(from, ["nav", direction], null if to.is_empty() else to)


func add_screen(id: String) -> void:
	if not _is_free(id, StudioMerge.ids(project.document["screens"])):
		return
	screen = id
	selected = ""
	others.clear()
	edit(func(document: Dictionary) -> void:
		document["screens"].append(StudioKit.blank_screen(id)))


func rename_screen(id: String) -> void:
	if id == screen or not _is_free(id, StudioMerge.ids(project.document["screens"])):
		return
	var old: String = screen
	screen = id
	edit(func(document: Dictionary) -> void:
		StudioMerge.find(document["screens"], old)["id"] = id
		if document["entry"] == old:
			document["entry"] = id)


func remove_screen(id: String) -> void:
	if project.document["screens"].size() == 1:
		_say("A theme needs at least one screen.")
		return
	screen = ""
	selected = ""
	others.clear()
	edit(func(document: Dictionary) -> void:
		var screens: Array = document["screens"]
		screens.erase(StudioMerge.find(screens, id))
		if document["entry"] == id:
			document["entry"] = screens[0]["id"])


func is_trying() -> bool:
	return _trial != null or stories.is_trying()


## Hands a key to the theme that is being tried.
func press(input: String) -> void:
	if _trial != null:
		_trial.press(input)
	else:
		stories.press(input)


## Keeps what was typed last, and ends the connection.
func finish() -> void:
	get_viewport().gui_release_focus()
	for open: StudioProject in [project, stories.project]:
		if open != null:
			await open._quiet()
	await client.close()


## Opens the theme for real, on the sample library, until `stop_trying`.
func try_it() -> void:
	if _trial != null or project == null:
		return
	if project.has_errors():
		_say("Fix the problems listed below first.")
		return
	_trial = MediaThemeView.new()
	_trial.art = canvas.art
	_stage.add_child(_trial)
	canvas.hide()
	_try.text = "Stop"
	_trial.requested.connect(_say_request)
	_trial.open_sample(project.document, _fixture)
	_say("Arrows move, Enter is OK and Escape is Back. Nothing is started for real.")
	_fit_trial()


func stop_trying() -> void:
	if _trial == null:
		return
	_trial.queue_free()
	_trial = null
	canvas.show()
	_try.text = "Try it"
	_say("")


func _show_tab(index: int) -> void:
	# A running preview would take the keys from the other page.
	stop_trying()
	stories.stop_trying()
	_theme_page.visible = index == 0
	stories.visible = index == 1


func _unhandled_key_input(event: InputEvent) -> void:
	if project == null or _trial != null or not _theme_page.is_visible_in_tree():
		return
	var key: InputEventKey = event
	if not key.pressed:
		return
	if key.is_command_or_control_pressed() and key.keycode in [KEY_Z, KEY_Y]:
		get_viewport().set_input_as_handled()
		if key.keycode == KEY_Y or key.shift_pressed:
			project.redo()
		else:
			project.undo()


func _on_canvas_key(event: InputEvent) -> void:
	if event is not InputEventKey or selected.is_empty():
		return
	var key: InputEventKey = event
	if not key.pressed or key.is_command_or_control_pressed():
		return
	if NUDGES.has(key.keycode):
		canvas.accept_event()
		var step: Vector2i = NUDGES[key.keycode] * (8 if key.shift_pressed else 1)
		var rects: Dictionary[String, Array] = {}
		for id: String in selection():
			var rect: Array = _node(id)["rect"].duplicate()
			rect[0] = clampi(rect[0] + step.x, 0, int(StudioKit.PAGE.x) - rect[2])
			rect[1] = clampi(rect[1] + step.y, 0, int(StudioKit.PAGE.y) - rect[3])
			rects[id] = rect
		place(rects)
	elif key.keycode == KEY_DELETE:
		canvas.accept_event()
		remove_nodes(selection())


func _set_on_node(id: String, path: Array, value: Variant) -> void:
	edit(func(document: Dictionary) -> void:
		var node: Dictionary = StudioMerge.find(_screen_of(document)["nodes"], id)
		_assign(node, path, value)
		# Text and pictures are either fixed or bound.
		var fixed: String = {"text": "label", "image": "assetId"}.get(node["kind"], "")
		if not fixed.is_empty() and value != null:
			if path == ["bind"]:
				node.erase(fixed)
			elif path == [fixed]:
				node.erase("bind"))


func _on_inspected(path: Array, value: Variant) -> void:
	if selected.is_empty():
		edit(func(document: Dictionary) -> void: _assign(document, path, value))
	else:
		_set_on_node(selected, path, value)


func _on_renamed(id: String) -> void:
	var old: String = selected
	if not _is_free(id, StudioMerge.ids(_screen_of(project.document)["nodes"])):
		_refresh()
		return
	selected = id
	edit(func(document: Dictionary) -> void:
		var target: Dictionary = _screen_of(document)
		var node: Dictionary = StudioMerge.find(target["nodes"], old)
		node["id"] = id
		_replace_links(target["nodes"], old, id)
		if target["initial"] == old:
			target["initial"] = id)


## Copies a picture into the workspace, which approves it, and uses it in the selected control.
func add_picture(path: String) -> void:
	var id: String = client.add_picture(path, inspector.assets)
	if id.is_empty():
		_say("That picture could not be copied.")
		return
	await _list_pictures()
	_set_on_node(selected, ["assetId"], id)


func _choose_picture() -> void:
	StudioUi.ask_for_file(self, StudioKit.PICTURES, add_picture)


## Also forgets loaded pictures, because a file may have been replaced.
func _list_pictures() -> void:
	inspector.assets = await client.assets()
	canvas.art = MediaThemeView.sample_art(client.assets_directory())


func _start_here() -> void:
	edit(func(document: Dictionary) -> void: _screen_of(document)["initial"] = selected)


## Sets a value, or removes it when `value` is null. Groups come and go with their contents.
static func _assign(target: Dictionary, path: Array, value: Variant) -> void:
	var key: String = path[0]
	if path.size() > 1:
		var group: Dictionary = target.get(key, {})
		_assign(group, path.slice(1), value)
		if group.is_empty():
			target.erase(key)
		else:
			target[key] = group
	elif value == null:
		target.erase(key)
	else:
		target[key] = value


## Points links at a new ID, or drops them when `new` is empty.
static func _replace_links(nodes: Array, old: String, new: String) -> void:
	for node: Dictionary in nodes:
		for direction: String in StudioKit.DIRECTIONS:
			if node.get("nav", {}).get(direction) == old:
				_assign(node, ["nav", direction], null if new.is_empty() else new)


func _is_free(id: String, taken: Array[String]) -> bool:
	if not StudioKit.is_id(id):
		_say("Names start with a lower-case letter, then use lower-case letters, digits or hyphens.")
		return false
	if taken.has(id):
		_say("%s is already taken." % id)
		return false
	return true


func _screen_of(document: Dictionary) -> Dictionary:
	return StudioMerge.find(document["screens"], screen)


func _node(id: String) -> Dictionary:
	var found: Variant = StudioMerge.find(_screen_of(project.document)["nodes"], id)
	return found if found is Dictionary else {}


func _refresh() -> void:
	var document: Dictionary = project.document
	var screens: Array[String] = StudioMerge.ids(document["screens"])
	# An edit by someone else can remove what was open here.
	if not screens.has(screen):
		screen = document["entry"] if screens.has(document["entry"]) else screens[0]
		selected = ""
		others.clear()
	var nodes: Array = _screen_of(document)["nodes"]
	var present: Array[String] = StudioMerge.ids(nodes)
	others = others.filter(func(id: String) -> bool: return present.has(id))
	if not present.has(selected):
		selected = "" if others.is_empty() else others.pop_back()
	var focusable: Array[String] = StudioMerge.ids(nodes.filter(StudioKit.can_focus))
	_fill(_screens, screens, screen)
	var front_first: Array[String] = StudioMerge.ids(nodes)
	front_first.reverse()
	_fill(_layers, front_first, selected)
	for id: String in others:
		_layers.select(front_first.find(id), false)
	_show_motion(document)
	var stranded: Array[String] = _show_problems(document)
	var sample: Dictionary = MediaThemeView.sample(_fixture)
	canvas.show_screen(document, screen, selected, others, stranded, sample, _motion.value)
	if selected.is_empty():
		inspector.show_theme(document)
	elif not others.is_empty():
		inspector.show_group(others.size() + 1, selected)
	else:
		var starts: bool = _screen_of(document)["initial"] == selected
		inspector.show_node(_node(selected), focusable, starts)
	_undo.disabled = project.head == 0 and project.is_saved()
	if project.is_saved():
		_status.text = "Saved, revision %d" % project.head
	else:
		_status.text = "Not saved yet" if project.has_errors() else "Saving…"


## The slider steps through the moment when the selected control takes focus. It is turned off
## rather than hidden, so that the page never moves under the pointer.
func _show_motion(document: Dictionary) -> void:
	var alone: bool = not selected.is_empty() and others.is_empty()
	_motion.editable = alone and StudioKit.can_focus(_node(selected))
	_motion.max_value = maxi(int(document["motion"]["focusMs"]), 1)
	if not _motion.editable:
		_motion.set_value_no_signal(0.0)


func _show_problems(document: Dictionary) -> Array[String]:
	var stranded: Array[String] = []
	_problems.clear()
	for issue: Dictionary in project.issues:
		var problem: Dictionary = StudioKit.explain(issue, document)
		var index: int = _problems.add_item(str(problem["text"]))
		_problems.set_item_metadata(index, problem)
		if issue["code"] == "FOCUS_UNREACHABLE" and problem["screen"] == screen:
			stranded.append(problem["node"])
	_problems.visible = _problems.item_count > 0
	return stranded


static func _fill(list: ItemList, names: Array[String], chosen: String) -> void:
	list.clear()
	for name_of: String in names:
		list.add_item(name_of)
	if names.has(chosen):
		list.select(names.find(chosen))
		list.ensure_current_is_visible()


func _list_projects() -> Array[Dictionary]:
	var themes: Array[Dictionary] = []
	themes.assign((await client.projects()).filter(
		func(entry: Dictionary) -> bool: return entry["kind"] == "theme"
	))
	_projects.clear()
	for entry: Dictionary in themes:
		_projects.add_item(str(entry["projectId"]))
		if project != null and entry["projectId"] == project.id:
			_projects.select(_projects.item_count - 1)
	return themes


func _on_any_change(notice: Dictionary) -> void:
	# Revision 0 means that someone created a project.
	if notice["revision"] == 0:
		_list_projects()
	if project != null and notice["projectId"] == project.id and notice["caller"] != "studio":
		_say("%s changed %s." % [notice["caller"], ", ".join(notice["changedIds"].map(str))])


func _say(text: String) -> void:
	_message.text = text


func _say_request(request: Dictionary) -> void:
	if request["action"] in ["launch_selection", "play_event"]:
		var title: String = _trial.navigator.library.title_of(str(request["workId"]))
		_say("Would start %s" % title)
	else:
		_say("Would run: %s" % StudioKit.words(str(request["action"])))


func _ask_about_conflict(paths: Array[String]) -> void:
	StudioUi.ask_about_conflict(self, project, paths)


func _ask_for_name(title: String, start_with: String, apply: Callable) -> void:
	StudioUi.ask_for_name(self, title, start_with, apply, _say)


## A new theme starts as a copy of one that comes with the app, or blank.
func _ask_for_start() -> void:
	var themes: Array[Dictionary] = []
	var folder: String = MediaFiles.root().path_join("themes")
	for file: String in DirAccess.get_files_at(folder):
		var found: Variant = JSON.parse_string(FileAccess.get_file_as_string(folder.path_join(file)))
		if found is Dictionary:
			themes.append(StudioClient.whole_numbers(found))
	var names: Array[String] = ["A blank page"]
	for theme: Dictionary in themes:
		names.append("A copy of %s" % theme["title"])
	themes.push_front({})
	StudioUi.ask_for_name(self, "Name the new theme", StudioKit.free_id("my-theme", _project_ids()),
		func(id: String, start: int) -> void: create_project(id, themes[start]), _say, names)


func _show_ai_setup() -> void:
	var dialog: AcceptDialog = AcceptDialog.new()
	dialog.title = "Connect AI"
	dialog.ok_button_text = "Close"
	var rows: VBoxContainer = VBoxContainer.new()
	var commands: Dictionary[String, String] = client.ai_commands()
	if commands.is_empty():
		rows.add_child(StudioUi.title("Build the connector first: cargo build --release -p theme-mcp"))
	else:
		rows.add_child(StudioUi.title(
			"Run one of these in a terminal on this computer, then ask your AI to change a theme or story.\n"
			+ "Its edits appear here as it makes them, and Undo reverts them."
		))
	for name_of: String in commands:
		rows.add_child(StudioUi.title(name_of))
		var row: HBoxContainer = HBoxContainer.new()
		var line: LineEdit = LineEdit.new()
		line.text = commands[name_of]
		line.editable = false
		line.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		row.add_child(line)
		row.add_child(StudioUi.button("Copy", "Copy this command",
			func() -> void: DisplayServer.clipboard_set(line.text)))
		rows.add_child(row)
	dialog.add_child(rows)
	dialog.confirmed.connect(dialog.queue_free)
	dialog.canceled.connect(dialog.queue_free)
	add_child(dialog)
	dialog.popup_centered(Vector2i(760, 0))


func _build_toolbar() -> void:
	var bar: HBoxContainer = HBoxContainer.new()
	_theme_page.add_child(bar)
	_projects.custom_minimum_size.x = 160.0
	_projects.item_selected.connect(
		func(index: int) -> void: open_project(_projects.get_item_text(index))
	)
	bar.add_child(_projects)
	bar.add_child(StudioUi.button("New", "Start a theme", _ask_for_start))
	_copy = StudioUi.button("Copy", "Start a new theme from this one", func() -> void:
		_ask_for_name("Name the copy", StudioKit.free_id(project.id.left(60), _project_ids()),
			copy_project))
	bar.add_child(_copy)
	bar.add_child(VSeparator.new())
	_undo = StudioUi.button("Undo", "Ctrl+Z. Also undoes edits by AI clients.",
		func() -> void: project.undo())
	_redo = StudioUi.button("Redo", "Ctrl+Y", func() -> void: project.redo())
	bar.add_child(_undo)
	bar.add_child(_redo)
	bar.add_child(VSeparator.new())
	_try = StudioUi.button("Try it", "Use this theme with the keyboard or a controller", func() -> void:
		if _trial == null:
			try_it()
		else:
			stop_trying())
	bar.add_child(_try)
	var fixtures: OptionButton = OptionButton.new()
	for id: String in FIXTURES:
		fixtures.add_item(FIXTURES[id])
	fixtures.item_selected.connect(func(index: int) -> void:
		_fixture = FIXTURES.keys()[index]
		stop_trying()
		if project != null:
			_refresh())
	bar.add_child(fixtures)
	var links: CheckBox = CheckBox.new()
	links.text = "Focus links"
	links.button_pressed = true
	links.toggled.connect(func(on: bool) -> void: canvas.show_links = on)
	bar.add_child(links)
	var is_on_tv: bool = _install.is_valid()
	_export = StudioUi.button("Use on this TV" if is_on_tv else "Export",
		"Make this the theme of this TV" if is_on_tv else "Pack this theme into one file to install on a TV",
		func() -> void:
		_export.disabled = true
		var path: String = await export_package()
		_export.disabled = false
		if path.is_empty():
			return
		if is_on_tv:
			_install.call(path)
		else:
			OS.shell_show_in_file_manager(path))
	bar.add_child(_export)
	# The TV has no terminal to run its commands in.
	if not is_on_tv:
		bar.add_child(StudioUi.button(
			"Connect AI", "Let an AI client edit these themes and stories with you", _show_ai_setup))
	_message.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_message.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	bar.add_child(_message)
	bar.add_child(_status)


func _build_work_area() -> void:
	_work_area.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_work_area.add_child(_build_left())
	var right: HSplitContainer = HSplitContainer.new()
	right.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_work_area.add_child(right)

	var middle: VBoxContainer = VBoxContainer.new()
	middle.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	right.add_child(middle)
	_stage.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_stage.clip_contents = true
	_stage.resized.connect(_fit_trial)
	middle.add_child(_stage)
	_stage.add_child(canvas)
	canvas.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	canvas.picked.connect(select)
	canvas.toggled.connect(toggle)
	canvas.placed.connect(place)
	canvas.linked.connect(link)
	canvas.added.connect(add_node)
	canvas.gui_input.connect(_on_canvas_key)
	_motion.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_motion.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	_motion.tooltip_text = "Drag to see this control take focus, moment by moment"
	_motion.value_changed.connect(func(_value: float) -> void: _refresh())
	var motion_row: HBoxContainer = HBoxContainer.new()
	motion_row.add_child(StudioUi.title("Focus motion"))
	motion_row.add_child(_motion)
	middle.add_child(motion_row)
	_problems.custom_minimum_size.y = 110.0
	_problems.item_selected.connect(func(index: int) -> void:
		var problem: Dictionary = _problems.get_item_metadata(index)
		if not str(problem["screen"]).is_empty():
			screen = problem["screen"]
			select(str(problem["node"])))
	middle.add_child(_problems)

	var scroll: ScrollContainer = ScrollContainer.new()
	scroll.custom_minimum_size.x = 330.0
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	right.add_child(scroll)
	inspector.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	inspector.changed.connect(_on_inspected)
	inspector.name_entered.connect(_on_renamed)
	inspector.started_here.connect(_start_here)
	inspector.arranged.connect(arrange)
	inspector.picture_wanted.connect(_choose_picture)
	scroll.add_child(inspector)


func _build_left() -> Control:
	var left: VBoxContainer = VBoxContainer.new()
	left.custom_minimum_size.x = 200.0
	left.add_child(StudioUi.title("Screens"))
	_screens.custom_minimum_size.y = 130.0
	_screens.item_selected.connect(
		func(index: int) -> void: show_screen(_screens.get_item_text(index))
	)
	left.add_child(_screens)
	left.add_child(StudioUi.row([
		StudioUi.button("Add", "Actions open screens by name: home, games, movies, details, history, event",
			func() -> void: _ask_for_name("Name the new screen", "details", add_screen)),
		StudioUi.button("Rename", "Rename this screen",
			func() -> void: _ask_for_name("Rename the screen", screen, rename_screen)),
		StudioUi.button("Remove", "Remove this screen", func() -> void: remove_screen(screen)),
	]))
	left.add_child(StudioUi.title("Add a control"))
	for kind: String in StudioKit.KINDS:
		var button: Button = StudioUi.button(str(StudioKit.KINDS[kind]["title"]),
			"Click, or drag onto the page", func() -> void: add_node(kind))
		button.alignment = HORIZONTAL_ALIGNMENT_LEFT
		button.set_drag_forwarding(
			func(_at: Vector2) -> Variant: return _drag_from_palette(button, kind),
			Callable(), Callable()
		)
		left.add_child(button)
	left.add_child(StudioUi.title("Layers, front first"))
	_layers.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_layers.custom_minimum_size.y = 120.0
	_layers.select_mode = ItemList.SELECT_MULTI
	_layers.multi_selected.connect(_on_layers_picked)
	left.add_child(_layers)
	left.add_child(StudioUi.row([
		StudioUi.button("Forward", "Move towards the front", func() -> void: reorder(selected, 1)),
		StudioUi.button("Back", "Move towards the back", func() -> void: reorder(selected, -1)),
		StudioUi.button("Delete", "Delete this control", func() -> void:
			if not selected.is_empty():
				remove_nodes(selection())),
	]))
	return left


## Shift or Ctrl picks several. The one that was clicked becomes the one to line up with.
func _on_layers_picked(index: int, on: bool) -> void:
	var names: Array[String] = []
	for item: int in _layers.get_selected_items():
		names.append(_layers.get_item_text(item))
	var clicked: String = _layers.get_item_text(index)
	if on:
		selected = clicked
		names.erase(clicked)
	else:
		selected = "" if names.is_empty() else names.pop_back()
	others = names
	_refresh.call_deferred()


func _project_ids() -> Array[String]:
	var ids: Array[String] = []
	for index: int in _projects.item_count:
		ids.append(_projects.get_item_text(index))
	return ids


static func _drag_from_palette(button: Button, kind: String) -> Dictionary:
	var preview: Label = Label.new()
	preview.text = button.text
	button.set_drag_preview(preview)
	return {"studio_kind": kind}


func _fit_trial() -> void:
	if _trial != null:
		StudioUi.fit_page(_trial, _stage)
