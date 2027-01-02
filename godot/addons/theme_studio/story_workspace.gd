@tool
class_name StoryWorkspace
extends VBoxContainer
## Writes a game's history: chapters and events on the left, the TV in the middle, fields on the
## right. Nothing here changes what a TV shows.

## What the preview opens, by screen. An empty ID follows what is selected.
const SCREENS: Dictionary[String, String] = {
	"": "What I am editing", "home": "Home", "details": "Game page", "history": "Full history",
	"event": "Event",
}

var project: StudioProject
var form: StoryForm = StoryForm.new()
## What is selected. Both are empty for the history itself.
var chapter: String = ""
var event: String = ""

## The games that a history can be about. The samples if it is not set before `start`.
var library: MediaLibraryView

var _client: StudioClient
var _install: Callable
var _projects: OptionButton = OptionButton.new()
var _outline: Tree = Tree.new()
var _problems: ItemList = ItemList.new()
var _message: Label = Label.new()
var _status: Label = Label.new()
var _welcome: Label = Label.new()
var _work_area: HSplitContainer = HSplitContainer.new()
var _stage: Control = Control.new()
var _preview: MediaThemeView
var _art: MediaArtCache
var _theme: Dictionary = {}
var _fixture: String = "mixed"
var _screen: String = ""
var _trying: bool = false
## What the preview was built from.
var _shown: Array = []
var _try: Button
## Buttons that need an open history.
var _tools: Array[Button] = []


## `install` is the same as that of `Studio`.
func _init(client: StudioClient, install: Callable = Callable()) -> void:
	_client = client
	_install = install
	_client.changed.connect(_on_any_change)
	_build_toolbar()
	_welcome.text = "Choose New to write a game's history, or Import to bring one in."
	_welcome.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_welcome.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	_welcome.size_flags_vertical = Control.SIZE_EXPAND_FILL
	add_child(_welcome)
	_build_work_area()
	add_child(_work_area)
	_work_area.hide()


## Call once the client is connected.
func start() -> void:
	var root: String = MediaFiles.root()
	_theme = JSON.parse_string(
		FileAccess.get_file_as_string(root.path_join("themes/stadia.theme.json"))
	)
	if library == null:
		library = MediaLibraryView.new(MediaThemeView.sample("mixed"))
	form.games = library.games()
	for game: String in form.games:
		form.editions[game] = library.editions_of(game)
	await _list_pictures()
	var stories: Array[String] = await _list_projects()
	if not stories.is_empty():
		await open_project(stories[0])


func create_project(id: String) -> void:
	var problem: String = await _create(id)
	if problem.is_empty():
		await open_project(id)
	else:
		_say(problem)


## Brings in a checked document. If its history is already here, this becomes its next revision.
func import_history(document: Dictionary) -> void:
	var id: String = document["id"]
	var known: Array[String] = await _list_projects()
	var revises: bool = known.has(id)
	if not revises:
		var problem: String = await _create(id)
		if not problem.is_empty():
			_say(problem)
			return
	await open_project(id)
	await project._quiet()
	_select("", "")
	project.edit(document)
	if revises:
		_say("%s is updated. Compare shows what changed, and Undo goes back." % id)
	elif not form.games.has(document["workId"]):
		_say("Imported. Its game, %s, is not in this library." % document["workId"])
	else:
		_say("Imported %s." % id)


func open_project(id: String) -> void:
	stop_trying()
	if project != null:
		project.close()
	project = StudioProject.new(_client, id, "history")
	project.updated.connect(_refresh)
	project.failed.connect(_say)
	project.conflicted.connect(func(paths: Array[String]) -> void:
		StudioUi.ask_about_conflict(self, project, paths))
	chapter = ""
	event = ""
	if await project.load_head():
		_welcome.hide()
		_work_area.show()
		await _list_projects()


## Edits a copy of the document. Returning false from `change` leaves the document alone.
func edit(change: Callable) -> void:
	var next: Dictionary = project.document.duplicate(true)
	if change.call(next) != false:
		_say("")
		project.edit(next)


func add_chapter() -> void:
	var chapters: Array = project.document["chapters"]
	var id: String = StudioKit.free_id("chapter", StudioMerge.ids(chapters))
	var after: int = StudioMerge.ids(chapters).find(chapter)
	chapter = id
	event = ""
	edit(func(document: Dictionary) -> void:
		var target: Array = document["chapters"]
		target.insert(target.size() if after < 0 else after + 1, StoryKit.blank_chapter(id)))


## Adds an event after the selected one.
func add_event() -> void:
	var chapters: Array = project.document["chapters"]
	if chapters.is_empty():
		_say("Add a chapter first.")
		return
	if chapter.is_empty():
		chapter = chapters[-1]["id"]
	var id: String = StudioKit.free_id("event", StoryKit.event_ids(project.document))
	var previous: String = event
	event = id
	edit(func(document: Dictionary) -> void:
		var events: Array = _chapter_of(document)["events"]
		var after: int = StudioMerge.ids(events).find(previous)
		events.insert(events.size() if after < 0 else after + 1, StoryKit.blank_event(id)))


func remove_selected() -> void:
	if chapter.is_empty():
		return
	var gone: String = event
	edit(func(document: Dictionary) -> void:
		var items: Array = document["chapters"] if gone.is_empty() else _chapter_of(document)["events"]
		items.erase(StudioMerge.find(items, chapter if gone.is_empty() else gone)))


## Moves the selected chapter or event one step. An event goes on into the next chapter.
func reorder(step: int) -> void:
	if chapter.is_empty():
		return
	var chapters: Array = project.document["chapters"]
	var place: int = StudioMerge.ids(chapters).find(chapter)
	if event.is_empty():
		move_chapter(chapter, place + step)
		return
	var events: Array = chapters[place]["events"]
	var to: int = StudioMerge.ids(events).find(event) + step
	if to >= 0 and to < events.size():
		move_event(event, chapter, to)
	elif place + step >= 0 and place + step < chapters.size():
		var next: Dictionary = chapters[place + step]
		move_event(event, str(next["id"]), 0 if step > 0 else next["events"].size())


func move_chapter(id: String, to: int) -> void:
	edit(func(document: Dictionary) -> bool:
		var chapters: Array = document["chapters"]
		if to < 0 or to >= chapters.size():
			return false
		var moved: Dictionary = chapters.pop_at(StudioMerge.ids(chapters).find(id))
		chapters.insert(to, moved)
		return true)


## `to` counts the places that are left once the event has been taken out.
func move_event(id: String, to_chapter: String, to: int) -> void:
	chapter = to_chapter
	event = id
	edit(func(document: Dictionary) -> void:
		var moved: Dictionary
		for from: Dictionary in document["chapters"]:
			var index: int = StudioMerge.ids(from["events"]).find(id)
			if index >= 0:
				moved = from["events"].pop_at(index)
		_chapter_of(document)["events"].insert(to, moved))


## What differs between two revisions, in words.
func compare(from: int, to: int) -> Array[Dictionary]:
	var reply: Dictionary = await _client.run("studio_diff", {
		"projectId": project.id, "fromRevision": from, "toRevision": to
	})
	var found: Array[Dictionary] = []
	if not reply["ok"]:
		_say(reply["message"])
		return found
	found.assign(reply["changes"].map(StoryKit.describe))
	return found


## Packs the saved history into one file and returns its path, or nothing if that failed.
func export_package() -> String:
	if not project.is_saved():
		_say("Fix the problems listed below first.")
		return ""
	var reply: Dictionary = await project.export_package()
	_say(reply["message"])
	return reply["path"]


## Hands the keyboard and controller to the preview until `stop_trying`.
func try_it() -> void:
	if project == null or project.view.is_empty():
		_say("Fix the problems listed below first.")
		return
	_trying = true
	_try.text = "Stop"
	_show_preview()
	_say("Arrows move, Enter is OK and Escape is Back. Nothing is started for real.")


func stop_trying() -> void:
	if not _trying:
		return
	_trying = false
	_try.text = "Try it"
	_say("")
	_show_preview()


func is_trying() -> bool:
	return _trying


func press(input: String) -> void:
	if _trying and _preview != null:
		_preview.press(input)


## Copies a picture into the workspace and uses it in one of the event's artifacts.
func add_picture(path: String, row: int) -> void:
	var id: String = _client.add_picture(path, form.assets)
	if id.is_empty():
		_say("That picture could not be copied.")
		return
	await _list_pictures()
	edit(func(document: Dictionary) -> void:
		_event_of(document)["artifacts"][row]["assetId"] = id)


func _unhandled_key_input(input: InputEvent) -> void:
	if project == null or _trying or not is_visible_in_tree():
		return
	var key: InputEventKey = input
	if not key.pressed or not key.is_command_or_control_pressed():
		return
	if key.keycode in [KEY_Z, KEY_Y]:
		get_viewport().set_input_as_handled()
		if key.keycode == KEY_Y or key.shift_pressed:
			project.redo()
		else:
			project.undo()


## Returns what went wrong, or nothing.
func _create(id: String) -> String:
	var reply: Dictionary = await _client.run("studio_create", {
		"projectId": id, "kind": "history", "operationId": StudioProject._operation()
	})
	return "" if reply["ok"] else str(reply["message"])


func _select(chapter_id: String, event_id: String) -> void:
	chapter = chapter_id
	event = event_id
	_refresh()


func _on_changed(path: Array, value: Variant) -> void:
	edit(func(document: Dictionary) -> void:
		var target: Dictionary = _selected_in(document)
		Studio._assign(target, path, value)
		if path == ["playWorkId"]:
			target.erase("editionId")
		if path == ["title"] and not chapter.is_empty():
			_name_after_title(document, target))


## A new chapter or event takes its lasting name from its first title.
func _name_after_title(document: Dictionary, target: Dictionary) -> void:
	var base: String = "chapter" if event.is_empty() else "event"
	if RegEx.create_from_string("^%s(-\\d+)?$" % base).search(str(target["id"])) == null:
		return
	target["id"] = StudioKit.free_id(
		StudioKit.to_id(str(target["title"]), base).left(60), _taken_ids(document)
	)
	_follow(target)


func _on_id_entered(id: String) -> void:
	if not StudioKit.is_id(id) or _taken_ids(project.document).has(id):
		_say("Choose another name. Use lower-case letters, digits and hyphens.")
		_refresh()
		return
	edit(func(document: Dictionary) -> void:
		var target: Dictionary = _selected_in(document)
		target["id"] = id
		_follow(target))


func _on_date_entered(text: String) -> void:
	var date: String = text.strip_edges()
	edit(func(document: Dictionary) -> void:
		var target: Dictionary = _event_of(document)
		var before: String = "" if target["date"] == null else str(target["date"])
		if target["displayDate"] == StoryKit.display_date(before):
			target["displayDate"] = StoryKit.display_date(date)
		target["precision"] = StoryKit.precision_of(date)
		target["date"] = null if date.is_empty() else date)


## Keeps a renamed chapter or event selected.
func _follow(target: Dictionary) -> void:
	if event.is_empty():
		chapter = target["id"]
	else:
		event = target["id"]


func _taken_ids(document: Dictionary) -> Array[String]:
	return StudioMerge.ids(document["chapters"]) if event.is_empty() else StoryKit.event_ids(document)


func _chapter_of(document: Dictionary) -> Dictionary:
	return StudioMerge.find(document["chapters"], chapter)


func _event_of(document: Dictionary) -> Dictionary:
	return StudioMerge.find(_chapter_of(document)["events"], event)


func _selected_in(document: Dictionary) -> Dictionary:
	if chapter.is_empty():
		return document
	return _chapter_of(document) if event.is_empty() else _event_of(document)


func _refresh() -> void:
	var document: Dictionary = project.document
	# An undo or someone else's edit can remove what was open here.
	if StudioMerge.find(document["chapters"], chapter) == null:
		chapter = ""
		event = ""
	elif StudioMerge.find(_chapter_of(document)["events"], event) == null:
		event = ""
	_show_outline(document)
	if chapter.is_empty():
		form.show_history(document)
	elif event.is_empty():
		form.show_chapter(_chapter_of(document))
	else:
		form.show_event(_event_of(document))
	_problems.clear()
	for issue: Dictionary in project.issues:
		var problem: Dictionary = StoryKit.explain(issue, document)
		var index: int = _problems.add_item(str(problem["text"]))
		_problems.set_item_tooltip(index, "%s %s" % [issue["path"], issue["repair"]])
		_problems.set_item_metadata(index, problem)
	_problems.visible = _problems.item_count > 0
	for button: Button in _tools:
		button.disabled = false
	if project.is_saved():
		_status.text = "Saved, revision %d" % project.head
	else:
		_status.text = "Draft, not saved yet" if project.has_errors() else "Saving…"
	if not _trying and _shown != _to_show():
		_show_preview()


func _to_show() -> Array:
	return [project.view, project.document["workId"], chapter, event]


func _show_outline(document: Dictionary) -> void:
	_outline.clear()
	var root: TreeItem = _outline.create_item()
	_describe(root, str(document["title"]), "", "")
	for part: Dictionary in document["chapters"]:
		var parent: TreeItem = _outline.create_item(root)
		_describe(parent, str(part["title"]), str(part["id"]), "")
		for item: Dictionary in part["events"]:
			var text: String = "%s  (%s)" % [item["title"], item["displayDate"]]
			_describe(_outline.create_item(parent), text, str(part["id"]), str(item["id"]))


func _describe(item: TreeItem, text: String, chapter_id: String, event_id: String) -> void:
	item.set_text(0, text)
	item.set_metadata(0, [chapter_id, event_id])
	if chapter_id == chapter and event_id == event:
		item.select(0)
		_outline.scroll_to_item(item)


func _show_preview() -> void:
	if _preview != null:
		_preview.queue_free()
		_preview = null
	if project == null:
		return
	_shown = _to_show().duplicate(true)
	if project.view.is_empty():
		return
	_preview = MediaThemeView.new()
	_preview.art = _art
	_stage.add_child(_preview)
	_preview.set_process_input(_trying)
	_preview.requested.connect(_say_request)
	var shown: Dictionary = {
		"id": project.id, "workId": project.document["workId"], "view": project.view
	}
	if form.games.has(shown["workId"]):
		shown["title"] = form.games[shown["workId"]]
	_preview.open_sample(_theme, _fixture, shown)
	var screen: String = _screen
	if screen.is_empty():
		screen = "history" if event.is_empty() else "event"
	_preview.start_on(screen, _event_to_show())
	StudioUi.fit_page(_preview, _stage)


## The selected event, or the first one of the selected chapter, if the preview has it yet.
func _event_to_show() -> String:
	for part: Dictionary in project.view["chapters"]:
		if part["id"] == chapter:
			var ids: Array[String] = StudioMerge.ids(part["events"])
			return event if ids.has(event) else ids[0]
	return ""


func _list_pictures() -> void:
	form.assets = await _client.assets()
	_art = MediaThemeView.sample_art(_client.assets_directory())


func _list_projects() -> Array[String]:
	var found: Array[String] = []
	for entry: Dictionary in await _client.projects():
		if entry["kind"] == "history":
			found.append(entry["projectId"])
	_projects.clear()
	for id: String in found:
		_projects.add_item(id)
		if project != null and id == project.id:
			_projects.select(_projects.item_count - 1)
	return found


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
		_say("Would start %s" % _preview.navigator.library.title_of(str(request["workId"])))
	else:
		_say("Would run: %s" % StudioKit.words(str(request["action"])))


func _ask_to_import() -> void:
	stop_trying()
	var dialog: StoryImport = StoryImport.new(_client)
	dialog.accepted.connect(import_history)
	add_child(dialog)
	dialog.popup_centered(Vector2i(900, 640))


func _show_comparison() -> void:
	if project.head < 2:
		_say("There is only one saved revision so far.")
		return
	var dialog: AcceptDialog = AcceptDialog.new()
	dialog.title = "Compare revisions"
	dialog.ok_button_text = "Close"
	var rows: VBoxContainer = VBoxContainer.new()
	var bar: HBoxContainer = HBoxContainer.new()
	var table: Tree = Tree.new()
	table.columns = 3
	table.hide_root = true
	table.column_titles_visible = true
	for column: int in 3:
		table.set_column_title(column, ["Changed", "Before", "After"][column])
	table.size_flags_vertical = Control.SIZE_EXPAND_FILL
	var picks: Array[SpinBox] = []
	var fill: Callable = func() -> void:
		var changes: Array[Dictionary] = await compare(int(picks[0].value), int(picks[1].value))
		# The dialog may have been closed, or another comparison may have finished first.
		if not is_instance_valid(table):
			return
		table.clear()
		var root: TreeItem = table.create_item()
		for change: Dictionary in changes:
			var item: TreeItem = table.create_item(root)
			for column: int in 3:
				var text: String = change[["what", "before", "after"][column]]
				item.set_text(column, text)
				item.set_tooltip_text(column, text)
				item.set_autowrap_mode(column, TextServer.AUTOWRAP_WORD_SMART)
		if changes.is_empty():
			table.create_item(root).set_text(0, "Nothing differs")
	for index: int in 2:
		var pick: SpinBox = SpinBox.new()
		pick.min_value = 1
		pick.max_value = project.head
		pick.value = project.head - 1 + index
		pick.value_changed.connect(func(_value: float) -> void: fill.call())
		picks.append(pick)
		bar.add_child(StudioUi.title(["From revision", "to"][index]))
		bar.add_child(pick)
	rows.add_child(bar)
	rows.add_child(table)
	dialog.add_child(rows)
	dialog.confirmed.connect(dialog.queue_free)
	dialog.canceled.connect(dialog.queue_free)
	add_child(dialog)
	dialog.popup_centered(Vector2i(1000, 600))
	fill.call()


func _build_toolbar() -> void:
	var bar: HBoxContainer = HBoxContainer.new()
	add_child(bar)
	_projects.custom_minimum_size.x = 160.0
	_projects.item_selected.connect(
		func(index: int) -> void: open_project(_projects.get_item_text(index))
	)
	bar.add_child(_projects)
	bar.add_child(StudioUi.button("New", "Start a game's history", func() -> void:
		StudioUi.ask_for_name(self, "Name the new history", "my-history", create_project, _say)))
	bar.add_child(StudioUi.button("Import", "Bring in a history as JSON", _ask_to_import))
	bar.add_child(VSeparator.new())
	_add_tool(bar, "Undo", "Ctrl+Z. Also undoes edits by AI clients.",
		func() -> void: project.undo())
	_add_tool(bar, "Redo", "Ctrl+Y", func() -> void: project.redo())
	bar.add_child(VSeparator.new())
	_try = _add_tool(bar, "Try it", "Use the preview with the keyboard or a controller",
		func() -> void:
			if _trying:
				stop_trying()
			else:
				try_it())
	bar.add_child(_options(SCREENS, func(id: String) -> void: _screen = id))
	bar.add_child(_options(Studio.FIXTURES, func(id: String) -> void: _fixture = id))
	_add_tool(bar, "Compare", "See what changed between two revisions", _show_comparison)
	var is_on_tv: bool = _install.is_valid()
	_add_tool(bar, "Use on this TV" if is_on_tv else "Export",
		"Show this history with its game" if is_on_tv else "Pack this history into one file",
		func() -> void:
			var path: String = await export_package()
			if path.is_empty():
				return
			if is_on_tv:
				_install.call(path)
			else:
				OS.shell_show_in_file_manager(path))
	_message.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_message.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	bar.add_child(_message)
	bar.add_child(_status)


func _add_tool(bar: HBoxContainer, text: String, hint: String, press: Callable) -> Button:
	var button: Button = StudioUi.button(text, hint, press)
	button.disabled = true
	_tools.append(button)
	bar.add_child(button)
	return button


func _options(names: Dictionary[String, String], apply: Callable) -> OptionButton:
	var button: OptionButton = OptionButton.new()
	for id: String in names:
		button.add_item(names[id])
	button.item_selected.connect(func(index: int) -> void:
		apply.call(names.keys()[index])
		_show_preview())
	return button


func _build_work_area() -> void:
	_work_area.size_flags_vertical = Control.SIZE_EXPAND_FILL
	var left: VBoxContainer = VBoxContainer.new()
	left.custom_minimum_size.x = 320.0
	_outline.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_outline.item_selected.connect(_on_outline_picked)
	_outline.set_drag_forwarding(_drag_item, _can_drop_item, _drop_item)
	left.add_child(_outline)
	left.add_child(StudioUi.row([
		StudioUi.button("Add chapter", "", add_chapter),
		StudioUi.button("Add event", "Adds it after the selected one", add_event),
	]))
	left.add_child(StudioUi.row([
		StudioUi.button("Move up", "Or drag it", func() -> void: reorder(-1)),
		StudioUi.button("Move down", "Or drag it", func() -> void: reorder(1)),
		StudioUi.button("Delete", "Delete what is selected", remove_selected),
	]))
	_work_area.add_child(left)

	var right: HSplitContainer = HSplitContainer.new()
	right.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_work_area.add_child(right)
	var middle: VBoxContainer = VBoxContainer.new()
	middle.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	right.add_child(middle)
	_stage.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_stage.clip_contents = true
	_stage.resized.connect(func() -> void:
		if _preview != null:
			StudioUi.fit_page(_preview, _stage))
	middle.add_child(_stage)
	_problems.custom_minimum_size.y = 110.0
	_problems.item_selected.connect(func(index: int) -> void:
		var problem: Dictionary = _problems.get_item_metadata(index)
		_select.call_deferred(problem["chapter"], problem["event"]))
	middle.add_child(_problems)

	var scroll: ScrollContainer = ScrollContainer.new()
	scroll.custom_minimum_size.x = 380.0
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	right.add_child(scroll)
	form.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	form.changed.connect(_on_changed)
	form.id_entered.connect(_on_id_entered)
	form.date_entered.connect(_on_date_entered)
	form.picture_wanted.connect(func(row: int) -> void:
		StudioUi.ask_for_file(self, StudioKit.PICTURES, add_picture.bind(row)))
	scroll.add_child(form)


func _on_outline_picked() -> void:
	var place: Array = _outline.get_selected().get_metadata(0)
	# Showing the outline selects its item again, which needs no answer.
	if place != [chapter, event]:
		stop_trying()
		_select.call_deferred(place[0], place[1])


func _drag_item(at: Vector2) -> Variant:
	var item: TreeItem = _outline.get_item_at_position(at)
	if item == null or item == _outline.get_root():
		return null
	var preview: Label = StudioUi.title(item.get_text(0))
	_outline.set_drag_preview(preview)
	_outline.drop_mode_flags = Tree.DROP_MODE_INBETWEEN | Tree.DROP_MODE_ON_ITEM
	return {"story_item": item.get_metadata(0)}


func _can_drop_item(at: Vector2, data: Variant) -> bool:
	return data is Dictionary and data.has("story_item") and _outline.get_item_at_position(at) != null


## Drops a chapter beside a chapter, and an event beside an event or into a chapter.
func _drop_item(at: Vector2, data: Variant) -> void:
	var moved: Array = data["story_item"]
	var target: Array = _outline.get_item_at_position(at).get_metadata(0)
	if target[0] == "" or moved == target:
		return
	var below: int = 1 if _outline.get_drop_section_at_position(at) > 0 else 0
	var chapters: Array = project.document["chapters"]
	if moved[1] == "":
		var places: Array[String] = StudioMerge.ids(chapters)
		places.erase(moved[0])
		if places.has(target[0]):
			move_chapter(moved[0], places.find(target[0]) + below)
		return
	var events: Array[String] = StudioMerge.ids(StudioMerge.find(chapters, target[0])["events"])
	events.erase(moved[1])
	move_event(moved[1], target[0], 0 if target[1] == "" else events.find(target[1]) + below)
