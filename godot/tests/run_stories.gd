extends SceneTree
## Writes, imports, rearranges and compares game histories on Theme Studio's Stories page.
## Run: godot --headless --path godot --script res://tests/run_stories.gd
## Needs a build of studio-core. Add `-- <png>` with a renderer to save pictures along the way.

const TIME_LIMIT: float = 60.0

var _failures: int = 0
var _studio: Studio = Studio.new()
var _stories: StoryWorkspace = _studio.stories
var _example: Dictionary


func _initialize() -> void:
	# A script error stops the checks without ending the program.
	create_timer(TIME_LIMIT).timeout.connect(quit.bind(1))
	root.content_scale_mode = Window.CONTENT_SCALE_MODE_DISABLED
	root.size = Vector2i(1600, 900)
	root.add_child(_studio)
	# A headless window ignores its size, so the studio does not follow it.
	_studio.size = Vector2(1600.0, 900.0)
	await process_frame
	var path: String = ProjectSettings.globalize_path("res://").path_join("..")
	_example = StudioClient.whole_numbers(JSON.parse_string(
		FileAccess.get_file_as_string(path.path_join("stories/steel-story.json"))
	))
	await _studio.start(OS.get_temp_dir().path_join("shelf-play-stories-%d" % OS.get_process_id()))
	_studio._tabs.current_tab = 1
	_expect(_stories.is_visible_in_tree(), "the Stories tab opens")
	await _check_writing()
	await _check_leap_day()
	await _check_picture(path)
	await _check_import()
	await _check_order()
	await _check_revision()
	await _check_preview()
	await _check_other_writer()
	await _check_export()
	await _studio.client.close()
	if _failures == 0:
		print("All story checks passed")
	quit(1 if _failures > 0 else 0)


func _check_writing() -> void:
	await _stories.create_project("lantern-story")
	await _settle()
	_expect(not _problem("introduction").is_empty(), "an empty introduction is named")
	_choose("workId", "lantern")
	_line("title", "Keeping the light on")
	_text("introduction", "How a small game outlived its shop.")
	_stories._select("chapter", "")
	_line("title", "Before the shop")
	_expect(_stories.chapter == "before-the-shop", "a first title names it: " + _stories.chapter)
	_line("title", "Before the shop closed")
	_expect(_stories.chapter == "before-the-shop", "a second title keeps the name")
	_stories.add_event()
	_line("title", "A demo on a cover disc")
	_expect(_stories.event == "a-demo-on-a-cover-disc", "so is the event: " + _stories.event)
	_line("date", "1998-04")
	_expect(_event()["displayDate"] == "April 1998", "the wording follows the date")
	_expect(_event()["precision"] == "month", "so does the precision")
	_line("displayDate", "Spring 1998")
	_line("date", "1998-05")
	_expect(_event()["displayDate"] == "Spring 1998", "the author's wording stays")
	_choose("category", "release")
	_text("summary", "The first level came free with a magazine.")
	_text("body", "Two hours of it fitted on the disc.")
	_line("sources/0/label", "The magazine")
	_line("sources/0/url", "http://example.com")
	await _settle()
	_expect(_problem("sources 1 url").begins_with("A demo on a cover disc"), "the address is named")
	_expect(_stories.project.head == 0, "it waits as a draft")
	_line("sources/0/url", "https://example.com/issue-4")
	_choose("playWorkId", "lantern")
	await _settle()
	_expect(_stories.project.issues.is_empty(), "nothing is left: %s" % [_stories.project.issues])
	_expect(_stories.project.is_saved(), "the finished history is saved")
	_expect(_stories._preview.navigator.screen == "event", "the TV shows the event")
	await _picture("writing")


func _check_leap_day() -> void:
	var project: StudioProject = _stories.project
	var head: int = project.head
	_line("date", "2003-02-29")
	await _settle()
	_expect(project.head == head, "an impossible day is not saved")
	_expect(_problem("date").contains("not a real date"), "it is named: %s" % _problem("date"))
	_expect(project.issues[0]["path"] == "/chapters/0/events/0/date", "with its exact place")
	_expect(not _stories._preview.navigator.library.event(_stories.event).is_empty(),
		"the TV keeps the last good version")
	await _picture("leap-day")
	# The draft is still there after a restart.
	await _stories.open_project("lantern-story")
	await _settle()
	_stories._select("before-the-shop", "a-demo-on-a-cover-disc")
	_expect(_event()["date"] == "2003-02-29", "the draft comes back")
	_line("date", "2004-02-29")
	await _settle()
	_expect(_stories.project.head == head + 1, "a real leap day is saved")
	_expect(DirAccess.get_files_at(_studio.client.drafts_directory()).is_empty(),
		"no draft is left behind")


func _check_picture(path: String) -> void:
	var event: String = _stories.event
	_button("artifacts/add").pressed.emit()
	await _stories.add_picture(path.path_join("fixtures/art/orbit-art.webp"), 0)
	await _settle()
	_expect(not _problem("artifacts 1 caption").is_empty(), "a picture needs a caption")
	for field: String in ["caption", "alt", "credit", "rights"]:
		_line("artifacts/0/" + field, "The cover disc")
	await _settle()
	_expect(_stories.project.is_saved(), "the picture is saved")
	_expect(_event()["artifacts"][0]["assetId"] == "orbit-art", "it is the new file")
	_expect(_stories.event == event, "the event stays selected")
	while _stories._art.is_busy():
		await process_frame
	await _picture("artifact")
	_button("sources/add-file").pressed.emit()
	_line("sources/1/label", "A scan of the disc")
	await _settle()
	_expect(_stories.project.is_saved(), "a file can be a source")


func _check_import() -> void:
	var head: int = _stories.project.head
	var dialog: StoryImport = StoryImport.new(_studio.client)
	_stories.add_child(dialog)
	var good: String = JSON.stringify(_example, "  ")
	var twice: String = good.replace("\"id\": \"freeware\",", "\"id\": \"freeware\", \"id\": \"b\",")
	var cases: Dictionary[String, String] = {
		twice: "is here twice",
		good.replace("1993-10", "1993-13"): "/chapters/0/events/0/date",
		good.replace("An Amiga Power", "<script>An</script>"): "/chapters/0/events/0/summary",
		good.replace("\"freeware\"", "\"frozen-saves\""): "/chapters/1/events/1/id",
		good.left(900): "line ",
	}
	for text: String in cases:
		dialog.text.text = text
		await dialog.check()
		var said: String = dialog.problems.get_item_text(0)
		_expect(said.contains(cases[text]), "%s should name %s" % [said, cases[text]])
		_expect(dialog.get_ok_button().disabled, "it cannot come in yet")
	_expect(_stories.project.head == head, "nothing was saved")
	dialog.text.text = good
	await dialog.check()
	_expect(not dialog.get_ok_button().disabled, "the corrected text can come in")
	dialog.queue_free()
	await _stories.import_history(dialog._document)
	await _settle()
	_expect(_stories.project.id == "steel-story", "the import opens")
	_expect(_stories.project.is_saved() and _stories.project.document == _example,
		"it holds the whole history")
	await _picture("imported")


func _check_order() -> void:
	var before: Dictionary = _stories.project.document
	_stories._select("keeping-it-playable", "freeware")
	_stories.reorder(-1)
	_expect(_stories.chapter == "drawing-the-city", "an event moves into the chapter before")
	_expect(_event_ids(0)[-1] == "freeware", "at its end")
	_stories.reorder(1)
	await _settle()
	_expect(_stories.project.document == before, "and back again")
	_stories._select("new-ways-in", "")
	_stories.reorder(-1)
	await _settle()
	_expect(_stories.project.document["chapters"][1]["id"] == "new-ways-in", "a chapter moves")
	await _stories.project.undo()
	# Drag the last event onto the first chapter.
	_stories._drop_item(_row("Drawing the city"), {
		"story_item": ["return-to-union-city", "original-on-steam"]
	})
	await _settle()
	var events: Array = _stories.project.document["chapters"][0]["events"]
	_expect(events[0]["id"] == "original-on-steam", "a dropped event lands at the start")
	await _stories.project.undo()
	_expect(_stories.project.document == before, "undo restores the order")


## A revision with 16 events, in another order.
func _check_revision() -> void:
	var from: int = _stories.project.head
	var next: Dictionary = _example.duplicate(true)
	var events: Array = next["chapters"][3]["events"]
	for number: int in 7:
		var first: Dictionary = events[0]
		var event: Dictionary = first.duplicate(true)
		event["id"] = "patch-%d" % number
		event["title"] = "Patch %d" % number
		events.append(event)
	var opening: Array = next["chapters"][0]["events"]
	opening.reverse()
	opening[0]["title"] = "The fax"
	await _stories.import_history(next)
	await _settle()
	var project: StudioProject = _stories.project
	_expect(project.view["eventCount"] == 16, "the TV gets 16 events")
	var changes: Array[Dictionary] = await _stories.compare(from, project.head)
	var what: Array = changes.map(func(change: Dictionary) -> String: return change["what"])
	for expected: String in [
		"drawing-the-city: Order", "drawing-the-city/sequel-by-fax: Title",
		"return-to-union-city/patch-6",
	]:
		_expect(what.has(expected), "the comparison lists %s: %s" % [expected, what])
	_expect(changes.size() == 10 or changes.size() == 9, "and little else: %s" % [what])
	# A headless window has no place for a dialog.
	if DisplayServer.get_name() != "headless":
		_stories._show_comparison()
		await create_timer(0.3).timeout
		await _picture("compare")
		for child: Node in _stories.get_children():
			if child is AcceptDialog:
				child.queue_free()
	await project.undo()
	await _settle()
	_expect(project.document == _example, "undo goes back to the version before")


func _check_preview() -> void:
	_stories._select("keeping-it-playable", "freeware")
	_stories.try_it()
	var asked: Array[String] = []
	_stories._preview.requested.connect(
		func(request: Dictionary) -> void: asked.append(request["action"])
	)
	_stories._preview.press("down")
	_stories._preview.press("ok")
	_expect(asked == ["play_event"], "Play is only recorded: %s" % [asked])
	_stories.stop_trying()
	_stories._fixture = "no-edition"
	_stories.try_it()
	asked.clear()
	_stories._preview.requested.connect(
		func(request: Dictionary) -> void: asked.append(request["action"])
	)
	_stories._preview.press("down")
	_stories._preview.press("ok")
	_expect(not asked.has("play_event"), "a missing edition is not started: %s" % [asked])
	_stories.stop_trying()
	_stories._fixture = "mixed"
	# A story about a game that is not here still shows, with Play turned off.
	_stories.edit(func(document: Dictionary) -> void:
		document["workId"] = "unknown-game"
		_stories._event_of(document)["playWorkId"] = "unknown-game")
	await _settle()
	var nav: MediaNavigator = _stories._preview.navigator
	_expect(nav.library.event("freeware")["playWorkId"] == "unknown-game", "the target is kept")
	for node: Dictionary in nav.screen_nodes():
		if node.get("action") == "play_event":
			_expect(nav.is_disabled(str(node["id"])), "Play is off")
	var choice: OptionButton = _stories.form.editor("playWorkId")
	_expect(choice.text.contains("not in this library"), "the form says why: " + choice.text)
	for screen: String in ["home", "details", "history"]:
		_stories._screen = screen
		_stories._show_preview()
		_expect(_stories._preview.navigator.screen == screen, "%s shows" % screen)
	await _picture("history-screen")
	_stories._screen = ""
	await _stories.project.undo()
	await _settle()


func _check_other_writer() -> void:
	var other: StudioClient = StudioClient.new()
	root.add_child(other)
	await other.open(_studio.client._workspace)
	var first: Dictionary = _example["chapters"][0]["events"][0]
	var event: Dictionary = first.duplicate(true)
	event["title"] = "Count the windows"
	var reply: Dictionary = await other.run("studio_apply", {
		"projectId": "steel-story",
		"baseRevision": _stories.project.head,
		"operationId": StudioProject._operation(),
		"changes": [{"op": "put_event", "chapterId": "drawing-the-city", "event": event}],
	})
	_expect(reply["ok"], "a second client saves: %s" % [reply])
	# This edit is made before Studio has heard about the other one.
	_stories._select("", "")
	_line("title", "Back to Union City")
	await _settle()
	var document: Dictionary = _stories.project.document
	_expect(document["title"] == "Back to Union City", "this edit is kept")
	_expect(document["chapters"][0]["events"][0]["title"] == "Count the windows", "so is theirs")
	_expect(_stories.project.is_saved(), "both are saved")
	await other.close()


func _check_export() -> void:
	var path: String = await _stories.export_package()
	_expect(path.ends_with("steel-story-%d.mchistory" % _stories.project.head), "it is named")
	var package: ZIPReader = ZIPReader.new()
	_expect(package.open(path) == OK, "Godot can open the package")
	_expect(package.get_files().has("history.json"), "it holds the history")
	package.close()
	await _studio._list_projects()
	_expect(_studio._projects.item_count == 0, "histories stay out of the list of themes")


func _event_ids(chapter: int) -> Array[String]:
	var events: Array = _stories.project.document["chapters"][chapter]["events"]
	return StudioMerge.ids(events)


func _event() -> Dictionary:
	return _stories._event_of(_stories.project.document)


## The listed problem that mentions a field.
func _problem(field: String) -> String:
	for index: int in _stories._problems.item_count:
		if _stories._problems.get_item_text(index).contains(", %s:" % field):
			return _stories._problems.get_item_text(index)
	return ""


func _row(text: String) -> Vector2:
	var item: TreeItem = _stories._outline.get_root().get_first_child()
	while item.get_text(0) != text:
		item = item.get_next()
	return _stories._outline.get_item_area_rect(item).get_center()


func _settle() -> void:
	await _stories.project._quiet()
	await process_frame


func _line(path: String, text: String) -> void:
	var line: LineEdit = _stories.form.editor(path)
	line.text = text
	line.text_submitted.emit(text)


func _text(path: String, text: String) -> void:
	var edit: TextEdit = _stories.form.editor(path)
	edit.text = text
	edit.focus_exited.emit()


func _button(path: String) -> Button:
	return _stories.form.editor(path)


func _choose(path: String, value: String) -> void:
	var choice: OptionButton = _stories.form.editor(path)
	for index: int in choice.item_count:
		if choice.get_item_metadata(index) == value:
			choice.select(index)
			choice.item_selected.emit(index)
			return
	_expect(false, "%s offers %s" % [path, value])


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
