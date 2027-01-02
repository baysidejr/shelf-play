extends SceneTree
## Uses the TV app on a running library service, as somebody on the sofa would.
## `crates/media-core/tests/tv.rs` prepares the library and starts this, once for the library and once
## with `--part=store`. With a renderer,
## `--pictures=<directory>` saves a picture of each sheet.

const TIME_LIMIT: float = 120.0
const STEPS: int = 600

var _failures: int = 0
## For whoever reads why it failed.
var _waits_for: String = ""
var _pictures: String = ""
var _live: LiveHost
var _view: MediaThemeView
var _notices: Array[String] = []
var _taps: int = 0


func _initialize() -> void:
	create_timer(TIME_LIMIT).timeout.connect(func() -> void:
		push_error("The TV app did not get to the end in time. It waited until %s. %s" % [_waits_for, _notices])
		quit(1))
	for argument: String in OS.get_cmdline_user_args():
		if argument.begins_with("--pictures="):
			_pictures = argument.trim_prefix("--pictures=")
	await process_frame
	var scene: PackedScene = load("res://tv/main.tscn")
	var main: Node = scene.instantiate()
	root.add_child(main)
	_live = main.get("live")
	_view = main.get_node("%ThemeView")
	_live.noticed.connect(func(text: String) -> void: _notices.append(text))
	await _until("the shelves are full", func() -> bool:
		return (_view.navigator != null and _live.library.view.items("library.games", "", "").size() == 4))
	if "--part=store" in OS.get_cmdline_user_args():
		await _shop()
		await _write_a_history()
	else:
		await _use_the_library()
	await _live.client.close()
	if _failures == 0:
		print("All TV checks passed")
	quit(1 if _failures > 0 else 0)


func _use_the_library() -> void:
	await _listen()
	await _choose_a_copy()
	await _read_an_event()
	await _start_from_the_event()
	await _change_the_theme()
	await _design_a_theme()
	await _look_at_what_works()
	await _choose_for_this_computer()
	await _hide_a_title()
	await _replace_the_history()
	await _let_claude_write()
	await _share_a_timeline()
	await _use_a_cartridge()
	await _play_a_disc()
	await _use_a_tag()
	await _leave_and_stay()
	await _come_home()


## Every key makes the sound of what it did, and the owner's own files go first.
func _listen() -> void:
	var sounds: ThemeSounds = _live.sounds
	var heard: Array[String] = []
	var note: Callable = func(sound: String) -> void: heard.append(sound)
	sounds.played.connect(note)
	for key: Key in [KEY_RIGHT, KEY_LEFT, KEY_M]:
		await _press_key(key)
	await _until("Settings is ready", func() -> bool:
		return _live.settings != null and not _live.settings.is_busy)
	for key: Key in [KEY_DOWN, KEY_UP, KEY_UP, KEY_ESCAPE]:
		await _press_key(key)
	_expect(heard == ["move", "move", "ok", "move", "move", "stop", "back"], "the keys sound: %s" % [heard])
	_expect(_live.settings == null, "Back closes Settings")
	sounds.played.disconnect(note)

	var own: String = _live.client.data.path_join("sounds/stadia")
	DirAccess.make_dir_recursive_absolute(own)
	var usual: AudioStream = sounds.stream_of("intro")
	_expect(usual != null and sounds.stream_of("play") != null, "the theme has sounds")
	var ours: PackedByteArray = FileAccess.get_file_as_bytes("res://addons/media_ui/sounds/wood/ok.ogg")
	var file: FileAccess = FileAccess.open(own.path_join("intro.ogg"), FileAccess.WRITE)
	file.store_buffer(ours)
	file.close()
	file = FileAccess.open(own.path_join("play.mp3"), FileAccess.WRITE)
	file.store_string("This is not a sound.")
	file.close()
	sounds.use("glow", own)
	_expect(sounds.stream_of("intro").get_length() < usual.get_length(), "the owner's file goes first")
	_expect(sounds.stream_of("play") != null, "a broken file leaves the usual sound")


func _press_key(key: Key) -> void:
	for is_down: bool in [true, false]:
		var event: InputEventKey = InputEventKey.new()
		event.keycode = key
		event.pressed = is_down
		Input.parse_input_event(event)
		await process_frame
	await process_frame


func _choose_a_copy() -> void:
	var navigator: MediaNavigator = _view.navigator
	await _until("the first game is selected", func() -> bool:
		return navigator.work == "steel-sky" and _live.library.view.has_details("steel-sky"))
	_expect(navigator.focus == "play", "Home starts on Play")
	_live.press("ok")
	await _sheet("Which copy of Beneath a Steel Sky?")
	await _picture("choose-a-copy")
	var both: Array[String] = ["Remake • GOG", "Remake • Steam"]
	_expect(_live.sheet.rows == both,
		"both stores are offered: %s" % [_live.sheet.rows])
	# AC-8: the focus stays on the sheet.
	for input: String in ["up", "left", "right", "home", "play", "down", "down", "down"]:
		_live.press(input)
		var owner: Control = root.gui_get_focus_owner()
		_expect(owner != null and _live.sheet.is_ancestor_of(owner), "%s stays on the sheet" % input)
	_expect(navigator.focus == "play" and navigator.screen == "home", "the theme did not move")
	_live.press("back")
	await _no_sheet()
	_expect(_view._views["play"].has_focus(), "the theme has the focus back")
	_live.press("ok")
	await _sheet("Which copy of Beneath a Steel Sky?")
	_live.press("down")
	_live.press("ok")
	await _sheet("Use this copy from now on?")
	_live.press("down")
	_live.press("ok")
	await _notice("Starting Beneath a Steel Sky")
	# Now it is known which copy to start.
	_live.press("play")
	await _notice("Starting Beneath a Steel Sky")


func _read_an_event() -> void:
	var navigator: MediaNavigator = _view.navigator
	for input: String in ["right", "down", "ok"]:
		_live.press(input)
	_expect(navigator.screen == "history", "the story button opens the history")
	for input: String in ["right", "right", "right"]:
		_live.press(input)
	_expect(navigator.event == "freeware", "the line goes to the fourth event: %s" % navigator.event)
	await _until("an event that stays on the line counts as read, and those passed by don't", func() -> bool:
		var place: Dictionary = _live.library.view.place_in("steel-sky")
		return place.get("eventId", "") == "freeware" and place["read"] == 1)
	_live.press("ok")
	_expect(navigator.screen == "event", "the place stays while the history is read again")


func _start_from_the_event() -> void:
	_live.press("down")
	_expect(_view.navigator.focus == "play", "Play is below the text")
	_live.press("ok")
	await _sheet("Which copy of Beneath a Steel Sky?")
	await _picture("another-release")
	_live.press("ok")
	await _notice("Starting Beneath a Steel Sky")


## AC-22: another theme shows the same event, with the same control in focus.
func _change_the_theme() -> void:
	var before: Dictionary = _view.navigator.anchor()
	await _choose_in_settings("Install column-1.mctheme")
	await _until("the other theme is on the screen", func() -> bool:
		return _view.navigator.anchor() == before and _view.navigator._theme["title"] != "Stadia")
	await _until("the theme counts as working", func() -> bool:
		var looks: Dictionary = (await _live.client.read("/appearance"))["body"]
		return looks["appearance"]["themeId"] == "column")
	_expect(_live.settings.list.has_focus(), "Settings stays open, in the new colors")
	await _picture("settings")
	for title: String in [
		"Nintendo Switch style", "Xbox Series style", "Steam Big Picture style", "Stadia", "Column"]:
		await _choose_in_settings("Theme")
		await _sheet("Which theme?")
		var steps: int = _live.sheet.rows.find(title) - _live.sheet.chosen
		for step: int in absi(steps):
			_live.press("down" if steps > 0 else "up")
		if title == "Column":
			await _picture("which-theme")
		_live.press("ok")
		await _until("%s is on the screen" % title, func() -> bool:
			return _view.navigator._theme["title"] == title \
				and _row("Theme") != null and _row("Theme").value == title)
		_expect(_view.navigator.anchor() == before, "the place stays in %s" % title)
		await _picture("settings-in-%s" % _live.theme_id)
	await _choose_in_settings("Larger text")
	await _until("the text is larger", func() -> bool: return _view.look().text_scale > 1.0)
	_expect(_view.navigator.anchor() == before, "the place stays")
	await _picture("settings-large")
	await _choose_in_settings("Larger text")
	await _until("the text is as before", func() -> bool: return _view.look().text_scale == 1.0)


## With a mouse and a keyboard, in the app itself.
func _design_a_theme() -> void:
	var keys: Array[String] = []
	var note: Callable = func(sound: String) -> void: keys.append(sound)
	await _open_editor()
	var editor: EditorScreen = _live.editor
	var studio: Studio = editor.studio
	_expect(studio.stories.form.games.get("steel-sky") == "Beneath a Steel Sky",
		"histories can be about the games that are here")
	await _picture("editor-first")
	_button_in(studio, "New").pressed.emit()
	await process_frame
	var dialog: ConfirmationDialog = studio.find_children("*", "ConfirmationDialog", true, false)[0]
	var field: LineEdit = dialog.find_children("*", "LineEdit", true, false)[0]
	var start: OptionButton = dialog.find_children("*", "OptionButton", true, false)[0]
	_live.sounds.played.connect(note)
	# None of these is a command for the TV while somebody types.
	field.text = ""
	for key: Key in [KEY_M, KEY_P]:
		await _type_key(key)
	_expect(field.text == "mp", "the field gets the letters: %s" % field.text)
	_expect(keys.is_empty() and _live.sheet == null, "typing is silent: %s" % [keys])
	_live.sounds.played.disconnect(note)
	for index: int in start.item_count:
		if start.get_item_text(index) == "A copy of Stadia":
			start.select(index)
	await _picture("editor-new")
	dialog.confirmed.emit()
	await _until("the copy is open", func() -> bool:
		return studio.project != null and studio.project.id == "mp" and studio.project.head > 0)
	var screens: Array = studio.project.document["screens"]
	_expect(screens.size() == 6, "it starts with all screens of Stadia")

	# Picks Play on the page and moves it with the keyboard.
	await process_frame
	var rect: Array = studio._node("play")["rect"]
	var middle: Vector2 = Vector2(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0)
	await _click(studio.canvas.global_position + studio.canvas.to_screen(middle))
	_expect(studio.selected == "play", "a click selects: %s" % studio.selected)
	await _type_key(KEY_RIGHT)
	_expect(studio._node("play")["rect"][0] == rect[0] + 1, "an arrow key moves it")
	await _until("it is saved", func() -> bool: return studio.project.is_saved())
	await _picture("editor")

	# A controller tries the theme, and leaves that with its own button.
	studio.try_it()
	_live.repeat("down")
	await _picture("editor-trying")
	await _pad(JOY_BUTTON_BACK)
	_expect(not studio.is_trying() and _live.editor != null, "the trial stops and the editor stays")

	_button_in(studio, "Use on this TV").pressed.emit()
	await _until("the new theme is on the TV", func() -> bool:
		return _live.editor == null and _live.settings == null and _live.theme_id == "mp")
	_expect(root.content_scale_factor == 1.0, "everything has its usual size again")
	_expect(_view._views[_view.navigator.focus].has_focus(), "the remote works again")
	_expect(DirAccess.get_files_at(_live.client.data.path_join("inbox")).find("mp-2.mctheme") < 0,
		"nothing is left in the inbox")
	await _picture("own-theme")

	# The same theme is open next time. Escape and a controller leave.
	await _open_editor()
	await _until("the same theme is open", func() -> bool:
		return _live.editor.studio.project != null and _live.editor.studio.project.id == "mp")
	await _press_key(KEY_ESCAPE)
	await _until("Escape leaves the editor", func() -> bool: return _live.editor == null)
	await _until("Settings has the focus back", func() -> bool:
		return not _live.settings.is_busy and _live.settings.list.has_focus())
	await _open_editor()
	await _until("the editor is ready", func() -> bool: return _live.editor.studio.project != null)
	await _pad(JOY_BUTTON_B)
	await _until("B leaves the editor", func() -> bool: return _live.editor == null)
	await _until("Settings is ready again", func() -> bool: return not _live.settings.is_busy)
	# A page that is read again can take the focus in between.
	await _until("the right button goes back", func() -> bool:
		if _live.settings != null:
			await _click(Vector2(900.0, 300.0), MOUSE_BUTTON_RIGHT)
		return _live.settings == null)
	# The checks after this one know this theme.
	await _choose_in_settings("Theme")
	await _sheet("Which theme?")
	_live.sheet.close(_live.sheet.rows.find("Column"))
	await _until("Column is back", func() -> bool:
		return _live.theme_id == "column" and not _live.settings.is_busy)


## The editor asks for files itself on our own system, and puts a history on the TV.
func _write_a_history() -> void:
	await _open_editor()
	var studio: Studio = _live.editor.studio
	studio._tabs.current_tab = 1
	var text: String = FileAccess.get_file_as_string(
		MediaFiles.root().path_join("stories/steel-story.json"))
	var story: Dictionary = StudioClient.whole_numbers(JSON.parse_string(text))
	var game: String = studio.stories.form.games.find_key("Lantern")
	story["id"] = "lantern-story"
	story["workId"] = game
	await studio.stories.import_history(story)
	await _until("the history is saved", func() -> bool: return studio.stories.project.head > 0)
	OS.set_environment("XDG_CURRENT_DESKTOP", "media-center")
	StudioUi.ask_for_file(studio, StudioKit.PICTURES, func(_path: String) -> void: pass)
	var dialog: FileDialog = studio.find_children("*", "FileDialog", true, false)[0]
	_expect(dialog.visible and not dialog.use_native_dialog, "the app asks for a file itself")
	await _picture("editor-file")
	dialog.canceled.emit()
	await process_frame
	await _picture("editor-stories")
	_button_in(studio.stories, "Use on this TV").pressed.emit()
	await _until("the history is on the TV", func() -> bool:
		return _live.editor == null and _live.library.view.history_of(game) == "lantern-story")
	await _notice("The history is installed.")


## Finds its row with the mouse.
func _open_editor() -> void:
	await _open_page("Look")
	var screen: SettingsScreen = _live.settings
	await _until("a click opens a page", func() -> bool:
		await _click(screen.tabs.global_position + Vector2(40.0, 40.0))
		return screen.tabs.has_focus() and screen.page() == "Look")
	await _until("the page is there", func() -> bool: return _row("Theme editor") != null)
	var at: float = screen.list.rows.find(_row("Theme editor")) * SettingsList.STEP + 50.0
	await _click(screen.list.global_position + Vector2(80.0, at))
	await _until("the editor is ready", func() -> bool:
		return _live.editor != null and not _live.editor.studio.stories.form.games.is_empty())


func _button_in(parent: Node, text: String) -> Button:
	var found: Array[Node] = parent.find_children("*", "Button", true, false).filter(
		func(button: Node) -> bool: return button.get("text") == text)
	return found[0]


func _click(point: Vector2, button: MouseButton = MOUSE_BUTTON_LEFT) -> void:
	for is_down: bool in [true, false]:
		var event: InputEventMouseButton = InputEventMouseButton.new()
		event.button_index = button
		event.pressed = is_down
		event.position = point
		event.global_position = point
		root.push_input(event, true)
	await process_frame


func _pad(button: JoyButton) -> void:
	for is_down: bool in [true, false]:
		var event: InputEventJoypadButton = InputEventJoypadButton.new()
		event.button_index = button
		event.pressed = is_down
		Input.parse_input_event(event)
		await process_frame
	await process_frame


## A key with its letter.
func _type_key(key: Key) -> void:
	for is_down: bool in [true, false]:
		var event: InputEventKey = InputEventKey.new()
		event.keycode = key
		event.unicode = key + 32 if key >= KEY_A and key <= KEY_Z else 0
		event.pressed = is_down
		Input.parse_input_event(event)
		await process_frame
	await process_frame


func _look_at_what_works() -> void:
	await _choose_in_settings("What works on this computer")
	await _sheet("What works on this computer")
	await _picture("what-works")
	_live.press("ok")
	await _no_sheet()


func _choose_for_this_computer() -> void:
	await _choose_in_settings("Open films in")
	await _sheet("Open films in")
	await _picture("film-player")
	# VLC stands between the two where it is installed.
	var players: Array[String] = _live.sheet.rows
	_expect(players[0] == "This computer's own player" and players[-1] == "The player from player.json",
		"the players that are here: %s" % [players])
	_expect(_live.sheet.chosen == players.size() - 1, "the current one is in focus")
	for step: int in players.size() - 1:
		_live.press("up")
	_live.press("ok")
	await _notice("Films open in: This computer's own player")
	await _until("the page shows it", func() -> bool:
		return _row("Open films in").value == "This computer's own player")
	await _choose_in_settings("About Media Center")
	await _sheet("About Media Center")
	await _picture("about")
	_live.press("ok")
	await _no_sheet()
	await _enter_a_key()
	await _ask_others_about_games()
	await _look_at_the_folders()


## The services are stand-ins that take one key each.
func _enter_a_key() -> void:
	await _choose_in_settings("The Movie Database")
	await _sheet("The Movie Database needs a key")
	await _picture("needs-a-key")
	_live.press("ok")
	await _until("the keyboard is open", func() -> bool: return _live.settings.keys.visible)
	await process_frame
	for letter: String in "Wrong":
		_type(letter)
	await _picture("enter-a-key")
	var save: Array[String] = ["right", "right", "right", "ok"]
	for input: String in save:
		_live.press(input)
	await _notice("The Movie Database refuses this key. Look for a missing letter.")
	await _until("the page says so", func() -> bool: return _row("The Movie Database").value == "Refused")
	await _choose_in_settings("The Movie Database")
	await _sheet("The Movie Database")
	_live.press("down")
	_live.press("ok")
	await _until("the keyboard is open again", func() -> bool: return _live.settings.keys.visible)
	await process_frame
	_expect(_live.settings.keys.text.is_empty(), "the old key is not shown")
	for letter: String in "film-key":
		_type(letter)
	for input: String in save:
		_live.press(input)
	await _notice("The Movie Database takes your key.")
	await _open_page("Online services")
	await _until("all services are listed", func() -> bool: return _live.settings.list.rows.size() == 5)
	await _picture("services")


## GOG and Steam said what they know as soon as the service started.
func _ask_others_about_games() -> void:
	await _until("the facts are there", func() -> bool:
		var ratings: Array = _live.library.view.about("steel-sky").get("ratings", [])
		return ratings.size() == 2)
	var line: String = _live.library.view.text("selection.facts", "steel-sky", "")
	_expect(line == "1994 • 86% on GOG, 91% on Steam • Harbor Games • Adventure, Sci-fi", "the facts: " + line)
	var summary: String = _live.library.view.text("selection.summary", "steel-sky", "")
	_expect(summary.ends_with("against time."), "the description ends before the goods: " + summary)
	await _choose_in_settings("About Beneath a Steel Sky")
	await _sheet("Beneath a Steel Sky")
	await _picture("about-a-game")
	_live.press("down")
	_live.press("ok")
	await _notice("Asking again. This can take a minute.")

	await _choose_in_settings("Then ask")
	await _sheet("Who else should be asked?")
	await _picture("who-else")
	_live.press("down")
	_live.press("ok")
	await _sheet("IGDB needs a key")
	await _picture("igdb-key")
	_live.press("ok")
	for part: String in ["me", "secret"]:
		await _until("the keyboard is open", func() -> bool:
			return _live.settings.keys.visible and _live.settings.keys.text.is_empty())
		await process_frame
		for letter: String in part:
			_type(letter)
		for input: String in ["right", "right", "right", "ok"]:
			_live.press(input)
		await process_frame
	await _notice("IGDB takes your key.")
	await _open_page("Game information")
	await _until("IGDB is on the page", func() -> bool: return _live.settings.list.rows.size() == 3)
	await _picture("game-information")


func _type(letter: String) -> void:
	var key: InputEventKey = InputEventKey.new()
	key.unicode = letter.unicode_at(0)
	key.pressed = true
	root.push_input(key)


## Folders with films come and go by themselves, so there is nothing to look for.
func _look_at_the_folders() -> void:
	await _open_page("Games and films")
	await _until("the folders are listed", func() -> bool: return _row("films") != null)
	_expect(_row("gog") == null and _row("steam") == null, "games come from the accounts")
	await _picture("folders")
	await _choose_in_settings("films")
	await _sheet("films")
	_live.press("down")
	_live.press("ok")
	await _notice("films is off the list. Its files are still there.")
	await _until("the settings are ready", func() -> bool: return not _live.settings.is_busy)
	await _choose_in_settings("Show films again")
	await _notice("films is back.")


func _hide_a_title() -> void:
	var before: int = _live.library.view.items("library.games", "", "").size()
	await _choose_in_settings("Hide Beneath a Steel Sky")
	await _until("one title is gone", func() -> bool:
		return _live.library.view.items("library.games", "", "").size() == before - 1)
	_expect(_live.library.view.has_work(_view.navigator.work), "something else is selected")
	await _choose_in_settings("Show hidden titles")
	await _sheet("Put which title back?")
	_live.press("ok")
	await _until("it is back", func() -> bool:
		return _live.library.view.items("library.games", "", "").size() == before)
	_notices.clear()
	var event: Dictionary = {
		"route": "event", "role": "play", "workId": "steel-sky", "eventId": "freeware"}
	await _until("its history is back too", func() -> bool:
		_view.return_to(event)
		return _view.navigator.event == "freeware")


func _replace_the_history() -> void:
	await _choose_in_settings("Install steel-story-2.mchistory")
	await _sheet("Replace the history that you have?")
	_live.press("down")
	_live.press("ok")
	await _notice("The history is installed.")
	await _until("the new revision is read", func() -> bool:
		return _live.library.view.revision_of("steel-sky") == 2)
	_expect(_view.navigator.event == "freeware", "the event stays on the screen")


## The stand-in for Claude names one event that no page is behind.
func _let_claude_write() -> void:
	var before: Dictionary = _view.navigator.anchor()
	var orbit: String = _work_called("Orbit")
	_view.return_to({"route": "details", "role": "play", "workId": orbit})
	await _choose_in_settings("Write the timeline of Orbit")
	await _sheet("Claude needs a key")
	_live.press("ok")
	await _until("the keyboard is open", func() -> bool: return _live.settings.keys.visible)
	await process_frame
	for letter: String in "claude-key":
		_type(letter)
	for input: String in ["right", "right", "right", "ok"]:
		_live.press(input)
	await _notice("Claude takes your key.")
	await _sheet("Write a timeline of Orbit?")
	await _picture("write-a-timeline")
	_live.press("ok")
	await _notice("Claude writes about Orbit. This takes a few minutes.")
	await _open_page("Timelines")
	await _until("it is being written", func() -> bool: return _row("Orbit") != null)
	await _picture("timeline-writing")
	await _notice("The timeline of Orbit is ready to read in Settings.")
	await _until("the page shows it", func() -> bool: return _row("Read the timeline of Orbit") != null)
	await _picture("timelines")
	await _choose_in_settings("Read the timeline of Orbit")
	await _until("the draft is open", func() -> bool: return _row("Keep this timeline") != null)
	await _until("it can be used", func() -> bool: return not _live.settings.is_busy)
	_expect(_live.settings.list.rows.size() == 5, "two choices and three events")
	await _picture("timeline-draft")
	for input: String in ["down", "down", "ok"]:
		_live.press(input)
	await _sheet("An idea on a napkin")
	await _picture("timeline-event")
	_live.press("ok")
	await _sheet("The first room works")
	_live.press("down")
	_live.press("ok")
	await _no_sheet()
	await _until("it can be used again", func() -> bool: return not _live.settings.is_busy)
	for input: String in ["up", "up", "ok"]:
		_live.press(input)
	await _notice("Orbit has its timeline now.")
	await _until("the game has it", func() -> bool:
		return _live.library.view.revision_of(orbit) == 1)
	await _leave_settings()
	_view.return_to(before)


## Tide got its timeline by itself. Orbit has one that Claude wrote, and nobody else has it.
func _share_a_timeline() -> void:
	var before: Dictionary = _view.navigator.anchor()
	var works: MediaItems = _live.library.view.items("library.games", "", "")
	for index: int in works.size():
		var work: String = works.key(index)
		match _live.library.view.title_of(work):
			"Tide":
				await _until("the shared timeline is there", func() -> bool:
					return not _live.library.view.history_of(work).is_empty())
			"Orbit":
				_view.return_to({"route": "details", "role": "play", "workId": work})
	await _open_page("Timelines")
	await _until("the page is there", func() -> bool: return _row("Share the timeline of Orbit") != null)
	await _picture("shared-timelines")
	await _choose_in_settings("Share the timeline of Orbit")
	await _sheet("GitHub needs a key")
	await _picture("github-key")
	_live.press("ok")
	await _until("the keyboard is open", func() -> bool: return _live.settings.keys.visible)
	await process_frame
	for letter: String in "github-key":
		_type(letter)
	for input: String in ["right", "right", "right", "ok"]:
		_live.press(input)
	await _notice("GitHub takes your key.")
	await _sheet("Share the timeline of Orbit with everybody?")
	await _picture("share-a-timeline")
	_live.press("down")
	_live.press("ok")
	await _notice("Thank you. Others can get it in a few minutes.")
	await _until("it is shared", func() -> bool: return _row("Share the timeline of Orbit") == null)
	await _until("Settings can be used", func() -> bool: return not _live.settings.is_busy)
	await _open_page("Timelines")
	await _until("both count", func() -> bool:
		return _row("Check for shared timelines") != null \
			and _row("Check for shared timelines").value == "2 games")
	await _choose_in_settings("Check for shared timelines")
	await _notice("There is nothing new for your games.")
	await _leave_settings()
	_view.return_to(before)


## A drive is only looked at. It takes the owner to make it a cartridge, and a press to start its game.
func _use_a_cartridge() -> void:
	_plug_in("unplugged", "plugged")
	await _until("the drive is there", func() -> bool:
		return _live.library.devices["drives"] != [])
	_expect(_live.sheet == null, "a drive that is no cartridge does not interrupt")
	_live._on_requested({"action": "open_cartridges"})
	await _sheet("Cartridges")
	_expect(_live.sheet.rows[0] == "Make Red a cartridge", _live.sheet.rows[0])
	_live.press("ok")
	await _sheet("Which game is on this cartridge?")
	_live.press("ok")
	await _sheet("Is it the Orbit in your library?")
	await _picture("same-game")
	_live.press("ok")
	await _sheet("Trust Red to start Orbit?")
	await _picture("trust-a-cartridge")
	_live.press("down")
	_live.press("ok")
	await _notice("Orbit is ready to play from Red.")
	_expect(_live.library.view.text("device.cartridge", "", "") == "Ready", "the theme shows it")
	_plug_in("plugged", "unplugged")
	await _notice("Orbit is not connected any more.")
	_plug_in("unplugged", "plugged")
	await _sheet("Orbit")
	_plug_in("plugged", "unplugged")
	await _notice("Orbit is not connected any more.")
	# Nothing is left to play.
	await _no_sheet()
	_plug_in("unplugged", "plugged")
	await _sheet("Orbit")
	await _picture("cartridge")
	_live.press("ok")
	await _notice("Starting Orbit")


## AC-5: Disc says what is missing, and Movies is a place of its own.
func _play_a_disc() -> void:
	_live._on_requested({"action": "open_disc"})
	await _sheet("Disc")
	_expect(_live.sheet.rows == (["Close"] as Array[String]), "an empty drive can do nothing")
	_live.press("ok")
	await _no_sheet()
	_plug_in("taken-out", "inserted")
	await _sheet("Harbor Lights")
	await _picture("disc")
	_live.press("ok")
	await _notice("Starting Harbor Lights")
	_expect(_live.library.view.text("device.disc", "", "") == "Ready", "the theme shows the disc")
	var movies: MediaItems = _live.library.view.items("library.movies", "", "")
	_expect(movies.size() == 1 and movies.at(0)["title"] == "Harbor Lights", "the film is a title now")
	await _save_the_disc()


func _save_the_disc() -> void:
	_live._on_requested({"action": "open_disc"})
	await _sheet("Disc")
	await _picture("disc-choices")
	_expect(_live.sheet.rows[1] == "Save Harbor Lights on this computer", _live.sheet.rows[1])
	_live.press("down")
	_live.press("ok")
	await _sheet("What do you want to save?")
	_live.press("ok")
	await _sheet("Save Harbor Lights?")
	await _picture("save-a-disc")
	_live.press("down")
	_live.press("ok")
	await _notice("Saving Harbor Lights. Disc shows how far it is.")
	await _until("the copy is under way", func() -> bool:
		return _live.discs._jobs.any(func(job: Dictionary) -> bool: return job["percent"] == 34.0))
	_live._on_requested({"action": "open_disc"})
	await _sheet("Disc")
	_expect(_live.sheet.rows == (["Saving Harbor Lights: 34%", "Close"] as Array[String]),
		"the drive is busy: %s" % [_live.sheet.rows])
	await _picture("saving")
	_live.press("back")
	await _notice("Harbor Lights is saved. You find it under Movies.")
	await _until("the saved film is a title too", func() -> bool:
		return _live.library.view.items("library.movies", "", "").size() == 2)


## AC-1, EC-4: the reader's program is a stand-in that says what these files hold.
func _use_a_tag() -> void:
	var title: String = "Beneath a Steel Sky"
	_live.library.look_at("steel-sky")
	# Its program starts again after a moment when it ends.
	var reader: Dictionary = await _live.client.read("/tags")
	while reader["status"] != 200 or not reader["body"]["connected"]:
		await create_timer(0.1).timeout
		reader = await _live.client.read("/tags")
	await _choose_in_settings("Pair a tag with %s" % title)
	await _sheet("Hold a tag to the reader")
	await _picture("pair-a-tag")
	_tap("added")
	await _notice("That tag starts %s now." % title)
	await _no_sheet()
	_tap("removed")
	_tap("added")
	# Harbor Lights still plays, as far as anybody knows.
	await _notice("Welcome back")
	await _sheet("Start %s instead?" % title)
	await _picture("another-tag")
	_live.press("ok")
	await _no_sheet()
	_tap("removed")
	_tap("added")
	await _notice("Welcome back")
	await _sheet("Start %s instead?" % title)
	_live.press("down")
	_live.press("ok")
	await _notice("Starting %s" % title)
	await _try_devices(title)
	await _choose_in_settings("Forget the tags of %s" % title)
	await _notice("Its tags start nothing any more.")
	_tap("removed")
	_tap("added")
	await _notice("No title belongs to that tag yet. Settings pairs it with one.")


## MC-34: nothing starts while somebody tries things out.
func _try_devices(title: String) -> void:
	await _choose_in_settings("Try the remote and the reader")
	await _until("the trial is open", func() -> bool: return _live.sheet is TrialSheet)
	var trial: TrialSheet = _live.sheet
	_tap("removed")
	await _until("it says that the tag is gone", func() -> bool: return "taken away" in trial.lines[0])
	_tap("added")
	await _until("it knows the tag", func() -> bool:
		return trial.lines[0] == "Reader r1: a tag that starts %s" % title)
	for code: Key in [KEY_ENTER, KEY_F9]:
		var key: InputEventKey = InputEventKey.new()
		key.keycode = code
		key.pressed = true
		root.push_input(key)
	_expect(trial.lines[1] == "Key Enter means Ok", trial.lines[1])
	_expect(trial.lines[0] == "Key F9 does nothing in Media Center", trial.lines[0])
	await _picture("trial")
	_expect(_notices.is_empty(), "nothing started: %s" % [_notices])
	_live.press("back")
	_expect(_live.sheet == trial, "one press of Back is part of the trial")
	_live.press("back")
	await _no_sheet()
	await _choose_in_settings("How it runs")
	await _sheet("How it runs")
	await _picture("how-it-runs")
	_live.press("back")
	await _no_sheet()


func _tap(what: String) -> void:
	_taps += 1
	var path: String = _live.client.data.path_join("taps")
	DirAccess.make_dir_recursive_absolute(path)
	var file: FileAccess = FileAccess.open(path.path_join("draft"), FileAccess.WRITE)
	file.store_string("tokens." + what)
	file.close()
	DirAccess.rename_absolute(path.path_join("draft"), path.path_join("%d.tap" % _taps))


func _plug_in(from: String, to: String) -> void:
	var data: String = _live.client.data
	DirAccess.rename_absolute(data.path_join(from), data.path_join(to))


## MC-41 to MC-43: the stores are stand-ins with made-up games.
func _shop() -> void:
	_live._on_requested({"action": "open_store"})
	var store: StoreScreen = _live.store
	await _games(["Tide", "Harbor Lights 2", "Quiet Signals", "Orbit: Complete Edition",
		"The Long Lantern", "Night Market", "Steel Sky Stories", "Rooftops"])
	var spoken: String = store.grid.accessibility_name
	_expect(spoken == "Tide. GOG, In your library. Steam, $9.99", spoken)
	await _pictures_of(store)
	await _picture("store-both")
	_live.press("up")
	_expect(store.bar.has_focus(), "the choice of stores is above the games")
	_live.press("right")
	_live.press("ok")
	await _games(["Tide", "Harbor Lights II", "Orbit: Complete Edition", "The Long Lantern",
		"Steel Sky Stories"])
	_expect(store.grid.games.all(func(game: Dictionary) -> bool:
		return (game["offers"] as Array).size() == 1), "GOG alone shows only its own prices")
	await _pictures_of(store)
	await _picture("store-gog")
	_live.press("right")
	_live.press("ok")
	await _games(["Harbor Lights 2", "Quiet Signals", "Tide", "Night Market", "Long Lantern, The", "Rooftops"])
	for input: String in ["left", "left", "ok"]:
		_live.press(input)
	await _until("both are back", func() -> bool: return store.grid.games.size() == 8)
	await _buy_a_game(store)
	await _search_for_a_game(store)
	_live.press("up")
	for step: int in 4:
		_live.press("right")
	_expect(store.bar.spoken_name() == "Cart", store.bar.spoken_name())
	_live.press("ok")
	await _sheet("Which cart?")
	_live.press("down")
	_live.press("ok")
	await _notice("Opening Steam")
	await _notice("Welcome back")
	_live.press("home")
	_expect(_live.store == null, "Home leaves the store")
	await _choose_in_settings("Country for store prices")
	await _sheet("Which country do you buy in?")
	_live.press("ok")
	await _notice("The Store shows prices for Argentina.")
	await _choose_in_settings("Sign out of Steam in the Store")
	await _notice("Steam asks you to sign in next time.")
	await _get_games_from_the_accounts()
	await _make_a_cartridge()
	await _look_after_the_computer()


## Everything that the accounts have is on the shelves, and comes to this computer from there.
func _get_games_from_the_accounts() -> void:
	await _open_page("Games and films")
	await _until("the sign-ins are offered", func() -> bool:
		return _row("Sign in to GOG") != null and _row("Sign in to Steam") != null)
	await _picture("sign-in")
	for store: String in ["GOG", "Steam"]:
		await _choose_in_settings("Sign in to " + store)
		await _notice("Opening " + store)
		await _notice("Welcome back")
		await _until("the page shows it", func() -> bool: return _row("Your %s account" % store) != null)
	await _picture("signed-in")
	await _leave_settings()
	await _install("Night Market", "GOG", "Night Market is on its way. You can go on meanwhile.", "Installing, 64%")
	await _choose_in_settings("Installed games")
	await _until("the games are there", func() -> bool: return _row("Night Market") != null)
	_expect(_row("Night Market").value == "Installed", _row("Night Market").value)
	_expect(_row("Rooftops") == null, "the others are in the library")
	await _picture("installed-games")
	_live.press("back")
	await _leave_settings()
	await _install("Quiet Signals", "Steam", "Opening Steam", "Installing, 35%")


func _install(title: String, store: String, notice: String, state: String) -> void:
	await _until("%s is on the shelf" % title, func() -> bool: return not _work_called(title).is_empty())
	var work: String = _work_called(title)
	_view.return_to({"route": "details", "role": "play", "workId": work})
	_expect(_view._views["play"].spoken_name() == "Install, " + title, _view._views["play"].spoken_name())
	_live.library.look_at(work)
	await _until("its details are there", func() -> bool: return _live.library.view.has_details(work))
	await _picture("not-installed-" + store)
	_live.press("ok")
	await _sheet("Install %s?" % title)
	_expect(_live.sheet.rows == (["Install from " + store, "Not now"] as Array[String]), str(_live.sheet.rows))
	await _picture("install-from-" + store)
	_live.press("ok")
	await _notice(notice)
	if store == "Steam":
		await _until("Steam waits", func() -> bool: return _live.library.progress.get(work, "") == "Waiting")
	await _until("it is on its way", func() -> bool: return _live.library.progress.get(work, "") == state)
	_live.press("ok")
	await _sheet(title)
	_live.press("back")
	await _no_sheet()
	await _picture("installing-from-" + store)
	_view.return_to({"route": "games", "role": "library", "workId": work})
	await _picture("library-" + store)
	await _notice("%s is ready to play." % title)
	await _until("it can start", func() -> bool: return not _live.library.view.can_install(_work_called(title)))


func _work_called(title: String) -> String:
	var works: MediaItems = _live.library.view.items("library.games", "", "")
	for index: int in works.size():
		if _live.library.view.title_of(works.key(index)) == title:
			return works.key(index)
	return ""


func _make_a_cartridge() -> void:
	_leave_settings()
	_plug_in("unplugged", "plugged")
	await _until("the drive is there", func() -> bool:
		return _live.library.devices["drives"] != [])
	_live._on_requested({"action": "open_cartridges"})
	await _sheet("Cartridges")
	_expect(_live.sheet.rows[1] == "Copy a game to Red", _live.sheet.rows[1])
	_live.press("down")
	_live.press("ok")
	await _sheet("Which game goes on Red?")
	var games: Array[String] = _live.sheet.rows
	for step: int in games.find("Night Market"):
		_live.press("down")
	_live.press("ok")
	await _sheet("Make Red a cartridge with Night Market?")
	await _picture("copy-to-a-cartridge")
	_live.press("down")
	_live.press("ok")
	await _notice("Copying Night Market. Cartridges shows how far it is.")
	await _sheet("Night Market")
	_expect(_live.sheet.rows[0] == "Play", "it is a cartridge now")
	_live.press("back")
	await _no_sheet()


## Where the whole system is Media Center, it also updates the computer and turns it off.
func _look_after_the_computer() -> void:
	await _open_page("This computer")
	_expect(_row("Look for an update").value == "0.1.7", "the version is there")
	await _picture("system")
	await _open_page("About")
	_expect(_row("Leave Media Center") == null, "there is nothing to leave it for")
	_expect(_row("Version").value == "0.1.7", "the version is easy to find")
	await _picture("version")
	_leave_settings()
	_live.offer_to_leave()
	await _sheet("Turn off this computer?")
	_live.press("down")
	await _picture("turn-off")
	_live.press("ok")
	await _no_sheet()
	await _choose_in_settings("Look for an update")
	await _notice("Media Center looks for an update. This page says when one is ready.")
	await _turn_on_protected_discs()
	await _choose_in_settings("Go back to the version before")
	await _sheet("Go back?")
	_live.press("down")
	await _picture("go-back")
	_live.press("ok")
	await _no_sheet()
	await _let_another_computer_in()
	await _connect_things()


## What gets them from the internet is a stand-in that takes a second.
func _turn_on_protected_discs() -> void:
	await _choose_in_settings("Protected Blu-rays")
	await _sheet("Turn on Protected Blu-rays?")
	_live.press("down")
	await _picture("protected-blu-rays")
	_live.press("ok")
	await _notice("Getting it from the internet. This page says when it is ready.")
	await _notice("Protected Blu-rays play now.")
	await _until("the page shows it", func() -> bool: return _row("Key for MakeMKV") != null)
	_expect(_row("Protected Blu-rays").is_on and not _row("Protected DVDs").is_on, "only one is on")
	await _picture("protected-discs")
	await _choose_in_settings("Protected Blu-rays")
	await _notice("Protected Blu-rays: off")


func _let_another_computer_in() -> void:
	await _choose_in_settings("Remote access")
	await _until("remote access is there", func() -> bool: return _row("Let another computer in") != null)
	_expect(_row("Let another computer in").value == "Off", "nobody gets in at first")
	await _picture("remote-access")
	_live.press("ok")
	await _sheet("Let another computer in?")
	_live.press("down")
	await _picture("remote-access-question")
	_live.press("ok")
	await _until("the keyboard is open", func() -> bool: return _live.settings.keys.visible)
	await process_frame
	for letter: String in "octo-cat":
		_type(letter)
	for input: String in ["right", "right", "right", "ok"] as Array[String]:
		_live.press(input)
	await _notice("Getting the keys of octo-cat")
	await _notice("The keys of octo-cat open this computer")


## The programs of the system are stand-ins that know two networks, two devices and two outputs.
func _connect_things() -> void:
	await _choose_in_settings("Internet")
	await _until("the networks are there", func() -> bool: return _row("Home") != null)
	_expect(_row("Home").value == "Connected", "the network in use comes first")
	await _picture("wifi")
	await _down_to("Cafe")
	_live.press("ok")
	await _until("the keyboard is open", func() -> bool: return _live.settings.keys.visible)
	await process_frame
	for letter: String in "secret12":
		_type(letter)
	for input: String in ["right", "right", "right", "ok"] as Array[String]:
		_live.press(input)
	await _notice("Connecting to Cafe")
	await _notice("Connected to Cafe")
	await _choose_in_settings("Controllers and headphones")
	await _until("the devices are there", func() -> bool: return _row("Headphones") != null)
	_expect(_row("Pad").value == "Connected", "the controller works")
	await _picture("bluetooth")
	await _down_to("Headphones")
	_live.press("ok")
	await _sheet("Headphones")
	_live.press("down")
	_live.press("ok")
	await _notice("Connecting to Headphones")
	await _notice("Headphones is connected")
	await _choose_in_settings("Sound")
	await _until("the outputs are there", func() -> bool: return _row("TV") != null)
	_expect(_row("Volume").value == "45%", "the volume is there")
	await _picture("sound-output")
	await _down_to("Box")
	_live.press("ok")
	await _notice("The sound comes from Box")


func _down_to(label: String) -> void:
	await _until("nothing else happens", func() -> bool: return not _live.settings.is_busy)
	var list: SettingsList = _live.settings.list
	for step: int in list.rows.size():
		if list.rows[list.place].label == label:
			return
		_live.press("down")
	_expect(false, "there is a row " + label)


func _buy_a_game(store: StoreScreen) -> void:
	_live.press("down")
	_live.press("right")
	_live.press("ok")
	_expect(store.game.visible, "a game opens")
	_spoken_is(store.game, "Harbor Lights 2. Steam, $17.99, 10 percent off, the lower price. Add to Steam cart")
	await _pictures_of(store)
	await _picture("store-game")
	_live.press("left")
	_spoken_is(store.game, "Harbor Lights 2. GOG, $19.99. Add to GOG cart")
	_live.press("ok")
	await _notice("Opening GOG")
	_live.press("back")
	_expect(store.game.visible, "nothing else happens while a store opens")
	await _notice("Welcome back")
	_live.press("back")
	_expect(store.grid.has_focus() and store.grid.place == 1, "the same game is in focus again")


func _search_for_a_game(store: StoreScreen) -> void:
	_live.press("up")
	for step: int in 6:
		_live.press("right")
	_live.press("ok")
	_expect(store.keys.has_focus(), "Search opens the keyboard")
	for letter: String in "lantez":
		var key: InputEventKey = InputEventKey.new()
		key.unicode = letter.unicode_at(0)
		key.pressed = true
		root.push_input(key)
	_live.press("play")
	for input: String in ["up", "down", "right", "right", "right", "ok"]:
		_live.press(input)
	await _picture("store-search")
	for input: String in ["down", "down", "down", "right", "right", "right", "ok"]:
		_live.press(input)
	await _games(["The Long Lantern"])
	_expect(store.grid.games[0]["lowest"] == null, "equal prices have no winner")
	await _pictures_of(store)
	await _picture("store-results")


func _spoken_is(part: StorePart, expected: String) -> void:
	_expect(part.accessibility_name == expected, part.accessibility_name)


func _games(titles: Array[String]) -> void:
	var shown: Callable = func() -> Array:
		return _live.store.grid.games.map(func(game: Dictionary) -> String: return game["title"])
	await _until("the store shows %s" % [titles], func() -> bool: return shown.call() == titles)
	if shown.call() != titles:
		print("It shows %s" % [shown.call()])


func _pictures_of(store: StoreScreen) -> void:
	if not _pictures.is_empty():
		await create_timer(0.3).timeout
		await _until("the pictures are there", func() -> bool: return not store.grid.art.is_busy())


func _leave_and_stay() -> void:
	for press: int in 10:
		if _live.sheet == null:
			_live.press("back")
			await process_frame
	await _sheet("Leave Media Center?")
	_live.press("ok")
	await _no_sheet()


## AC-7: the Home command finds this app, which knows how to be started again.
func _come_home() -> void:
	_notices.clear()
	var program: String = MediaFiles.program("media-core")
	_expect(OS.create_process(program, ["--data", _live.client.data, "--home"]) > 0, program)
	await _notice("Welcome back")
	var file: String = FileAccess.get_file_as_string(_live.client.data.path_join("tv.json"))
	var app: Dictionary = JSON.parse_string(file)
	_expect(app["program"] == OS.get_executable_path(), "the app says where it is")
	_expect(app["arguments"][-1] == "--data=" + _live.client.data, "and what it shows")


## Opens the page that has this row, and presses it.
func _choose_in_settings(label: String) -> void:
	_open_settings()
	await _until("Settings is ready", func() -> bool: return not _live.settings.is_busy)
	for name_of: String in _live.settings.tabs.names:
		await _open_page(name_of)
		if _row(label) != null:
			break
	var there: Array = _live.settings.list.rows.map(func(row: SettingsRow) -> String: return row.label)
	_expect(_row(label) != null, "Settings has %s, and not only %s" % [label, there])
	_live.press("right")
	for step: int in _live.settings.list.rows.find(_row(label)):
		_live.press("down")
	_live.press("ok")


func _open_settings() -> void:
	if _live.settings == null:
		_live.press("menu")


func _open_page(name_of: String) -> void:
	_open_settings()
	var screen: SettingsScreen = _live.settings
	if screen.list.has_focus():
		_live.press("back")
	screen.tabs.place = screen.tabs.names.find(name_of)
	await screen.load_page(true)


func _leave_settings() -> void:
	if _live.settings != null:
		_live.settings.closed.emit()
		await process_frame


func _row(label: String) -> SettingsRow:
	var found: int = _live.settings.list.rows.find_custom(
		func(row: SettingsRow) -> bool: return row.label == label)
	return null if found < 0 else _live.settings.list.rows[found]


func _sheet(title: String) -> void:
	await _until("a sheet says %s" % title, func() -> bool:
		return (_live.sheet != null and _live.sheet.is_inside_tree()
			and _live.sheet.find_children("*", "Label", true, false)[0].get("text") == title))


func _no_sheet() -> void:
	await _until("the sheet is gone", func() -> bool: return _live.sheet == null)
	await process_frame


func _notice(text: String) -> void:
	await _until("a notice says %s" % text, func() -> bool: return not _notices.is_empty())
	var found: String = "" if _notices.is_empty() else _notices.pop_front()
	_expect(found == text, "expected the notice %s, got %s" % [text, found])


func _until(what: String, ready: Callable) -> void:
	_waits_for = what
	for step: int in STEPS:
		if await ready.call():
			return
		await create_timer(0.02).timeout
	push_error("%s, but it did not happen. Nothing after this can be right. %s" % [what, _notices])
	quit(1)
	await create_timer(TIME_LIMIT).timeout


func _picture(name: String) -> void:
	if _pictures.is_empty():
		return
	# The app draws nothing while nothing changes.
	var main: Control = _view.get_parent()
	main.queue_redraw()
	await RenderingServer.frame_post_draw
	root.get_texture().get_image().save_png(_pictures.path_join(name + ".png"))


func _expect(condition: bool, what: String) -> void:
	if not condition:
		_failures += 1
		push_error(what)
