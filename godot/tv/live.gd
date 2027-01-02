class_name LiveHost
extends Node
## Runs a theme on the real library: starts games, asks the questions that a theme may not ask, and
## remembers what was read.

## A short message for the viewer.
signal noticed(text: String)
## Shows what stands in for a theme that cannot start.
signal failed(reason: String)

## The built-in theme until somebody chooses another.
const FIRST_THEME: String = "stadia"
## Long enough to read what is starting.
const NOTICE_SECONDS: float = 1.5
## Somebody who stays this long at an event of a timeline has read it.
const READING_SECONDS: float = 2.0
const DESTINATIONS: Dictionary[String, String] = {
	"open_artifact": "Opening pictures",
	"shuffle": "Shuffle", "show_sources": "Opening sources",
}

## How long a round of the app may wait when nothing changes, in microseconds: while somebody uses the
## remote, some time after that, and behind another program. Long waits leave the processor alone.
const QUICK: int = 6_900
const CALM: int = 16_000
const RESTING: int = 100_000
const CALM_AFTER_SECONDS: float = 10.0
const LATE_SECONDS: float = 1.0 / 30.0

const RELOADS: Array[String] = [
	"library.changed", "history.changed", "launch.changed", "device.changed"]

var client: CoreClient = CoreClient.new()
var library: LiveLibrary = LiveLibrary.new(client)
var sheet: Sheet
var cartridges: CartridgeSheets = CartridgeSheets.new(self)
var discs: DiscSheets = DiscSheets.new(self)
var tags: TagSheets = TagSheets.new(self)
var packages: PackageRows = PackageRows.new(self)
var timelines: TimelinesPage = TimelinesPage.new(self)
var store: StoreScreen
var settings: SettingsScreen
var editor: EditorScreen
## The theme on the screen.
var theme_id: String = FIRST_THEME
var text_scale: float = 1.0
var reduced_motion: bool = false

var sounds: ThemeSounds = ThemeSounds.new()

var _view: MediaThemeView
## The theme whose sounds are in use, and whether a game started since the last key.
var _heard: String = ""
var _has_played: bool = false
## The launch that this app made way for.
var _playing: String = ""
var _away: bool = false
var _last_read: String = ""
var _window_mode: Window.Mode = Window.MODE_WINDOWED
var _calm: Timer = Timer.new()
## Frames that took longer than two should, while somebody used the remote.
var late_frames: int = 0
var _numbers: RandomNumberGenerator = RandomNumberGenerator.new()


func _init(view: MediaThemeView) -> void:
	_view = view
	add_child(client)
	add_child(library)
	add_child(sounds)
	add_child(HeldDirection.new(self))
	_calm.one_shot = true
	_calm.wait_time = CALM_AFTER_SECONDS
	_calm.timeout.connect(_wait_up_to.bind(CALM))
	add_child(_calm)


func _notification(what: int) -> void:
	match what:
		NOTIFICATION_APPLICATION_FOCUS_IN:
			_away = false
			wake()
		NOTIFICATION_APPLICATION_FOCUS_OUT:
			_away = true
			_calm.stop()
			_wait_up_to(RESTING)


func _process(delta: float) -> void:
	if delta > LATE_SECONDS and not _calm.is_stopped():
		late_frames += 1


## This sees every key first, whatever is in front.
func _input(event: InputEvent) -> void:
	wake()
	# Somebody types there.
	if editor == null or sheet != null:
		_listen(MediaRemoteInput.read(event))


## Plays the sound of a key after it did its work.
func _listen(input: String) -> void:
	if input.is_empty() or _heard.is_empty():
		return
	_has_played = false
	_answer.call_deferred(input, _spot())


func _answer(input: String, before: String) -> void:
	if _has_played:
		return
	if input in MediaNavigator.DIRECTIONS:
		sounds.play(ThemeSounds.STOP if _spot() == before else ThemeSounds.MOVE)
	else:
		sounds.play(ThemeSounds.BACK if input in ["back", "home"] else ThemeSounds.OK)


## What the remote is on, in whatever is in front. It is another text when that changes.
func _spot() -> String:
	if sheet != null:
		return "%d/%d" % [sheet.get_instance_id(), sheet.chosen]
	if settings == null and store == null:
		var at: MediaNavigator = _view.navigator
		return "/".join([at.screen, at.focus, at.focused_key(), at.in_filters, at.filter_of(at.focus),
			at.page_of(at.focus)])
	var owner: Control = get_viewport().gui_get_focus_owner()
	if owner == null:
		return ""
	return "/".join([owner.get_instance_id(), owner.get("place"), owner.get("row"), owner.get("column")])


## Answers quickly from now on.
func wake() -> void:
	if not _away and is_inside_tree():
		_wait_up_to(QUICK)
		_calm.start()


func _wait_up_to(microseconds: int) -> void:
	OS.low_processor_usage_mode_sleep_usec = microseconds


func open(data: String) -> void:
	_window_mode = get_window().mode
	# A screen on which nothing moves is not drawn again.
	OS.low_processor_usage_mode = true
	wake()
	# `media-core` finds the window by this title.
	get_window().title = "Media Center"
	_say_how_to_start(data)
	var problem: String = await client.open(data)
	if not problem.is_empty():
		failed.emit(problem)
		return
	var place: Dictionary = client.return_to
	await library.start(place)
	if not place.is_empty():
		await library.read_again(str(place["workId"]))
	await read_display()
	# A key can come as soon as the theme is there.
	_view.requested.connect(_on_requested)
	await show_theme(place)
	if _view.navigator == null:
		return
	cartridges.remember()
	discs.remember()
	await discs.follow_jobs()
	await timelines.follow()
	library.updated.connect(_show_library)
	client.changed.connect(_on_changed)
	_view.moved.connect(_on_moved)
	_on_moved()
	if not library.is_complete:
		library.reload()
	await tags.follow(true)


## Remote keys go to what is in front.
func press(input: String) -> void:
	if sheet != null:
		sheet.press(input)
	elif editor != null:
		editor.press(input)
	elif settings != null:
		settings.press(input)
	elif store != null:
		store.press(input)
	else:
		_view.press(input)


## A direction that somebody holds.
func repeat(direction: String) -> void:
	if editor == null or sheet != null:
		_listen(direction)
	press(direction)


## Shows the theme that the service chose, in the same place as the one before. A theme that does
## not open counts as a failed start, and after two of those the service chooses another.
func show_theme(place: Dictionary = {}) -> void:
	if _view.navigator != null:
		place = _view.navigator.anchor()
	var theme: Dictionary = {}
	var chosen: Dictionary = {}
	for attempt: int in 8:
		var today: Dictionary = Time.get_date_dict_from_system()
		today.erase("weekday")
		var reply: Dictionary = await client.write("/theme/start", today)
		if reply["status"] != 200 or reply["body"] == null:
			break
		chosen = reply["body"]
		var opens: bool = false
		if chosen.has("directory"):
			var directory: String = chosen["directory"]
			opens = _open(_read(directory.path_join("theme.json")), directory.path_join("assets"))
		else:
			opens = _open_built_in(str(chosen["id"]))
		if opens:
			theme = chosen
			break
	if theme.is_empty() and not _open_built_in(FIRST_THEME):
		_view.hide()
		failed.emit("The built-in theme is damaged.")
		return
	theme_id = theme.get("id", FIRST_THEME)
	_change_sounds()
	_view.show()
	if not place.is_empty():
		_view.return_to(place)
	if settings != null:
		settings.restyle(_view.look())
		if editor == null:
			settings.take_focus()
	if not theme.is_empty():
		# One for the layout, and one to draw it.
		await get_tree().process_frame
		await get_tree().process_frame
		await client.write("/theme/works", {"id": theme["id"]})


func close() -> void:
	await client.close()
	get_tree().quit()


## Another theme says hello. The same one that is only drawn again does not.
func _change_sounds() -> void:
	if theme_id == _heard:
		return
	_heard = theme_id
	sounds.use(_view.look().sounds, client.data.path_join("sounds").path_join(theme_id))
	sounds.play(ThemeSounds.INTRO)


## A theme that comes with this app.
func _open_built_in(id: String) -> bool:
	return _open(_read(MediaFiles.root().path_join("themes/%s.theme.json" % id)), "")


func _open(theme: Dictionary, assets: String) -> bool:
	if theme.is_empty():
		return false
	var old: MediaArtCache = _view.art
	_view.art = LiveArt.new(client, [assets])
	for issue: Dictionary in _view.open(theme, library.projection, reduced_motion, text_scale):
		if issue["severity"] == "error":
			_view.art = old
			return false
	library.view = _view.navigator.library
	return true


func _show_library() -> void:
	_view.use_library(library.view)
	_look_around()


func _on_changed(topics: Array[String]) -> void:
	if topics.has("app.closing"):
		get_tree().quit()
		return
	if topics.has("home.asked") and sheet is TrialSheet:
		var trial: TrialSheet = sheet
		trial.add_line("The green button arrives, also while this app is closed")
	elif topics.has("home.asked"):
		_playing = ""
		_come_to_front()
		_ask_about_what_is_behind()
	elif topics.has("launch.changed"):
		_follow_game()
	if topics.has("tag.used"):
		await tags.follow()
	if topics.is_empty() or topics.has("job.changed"):
		await discs.follow_jobs()
	if topics.is_empty() or topics.has("timeline.changed"):
		await timelines.follow()
		if settings != null:
			settings.news_for("Timelines")
	if topics.is_empty() or topics.any(func(topic: String) -> bool: return topic in RELOADS):
		await library.reload()
		await cartridges.follow()
		await discs.follow()


## Leaves the screen to a launch, and comes back when it is over. Windows keeps a new window behind the
## one in front, unless that one leaves.
func make_way_for(launch_id: String) -> void:
	_playing = launch_id
	await get_tree().create_timer(NOTICE_SECONDS).timeout
	if not _playing.is_empty():
		make_way()


## Lets another window come to the front.
func make_way() -> void:
	if OS.get_name() == "Windows":
		get_window().mode = Window.MODE_MINIMIZED


## Comes back when the game is over. A store client rarely says so, and then the remote's Home
## button does it.
func _follow_game() -> void:
	var asked: String = _playing
	if asked.is_empty():
		return
	var reply: Dictionary = await client.read("/launches/" + asked)
	if reply["status"] != 200 or _playing != asked:
		return
	var state: String = reply["body"]["state"]
	if state in ["ended", "failed"]:
		_playing = ""
		_come_to_front()
	if state == "failed":
		var receipt: Dictionary = reply["body"]
		var title: String = library.view.title_of(str(receipt["workId"]))
		noticed.emit(_why_not(title, str(receipt.get("errorCode", ""))))


## Leaves the place on the screen as it is. A game that runs keeps running behind this.
func _come_to_front() -> void:
	var window: Window = get_window()
	if window.mode == Window.MODE_MINIMIZED:
		window.mode = _window_mode
	window.grab_focus()
	noticed.emit("Welcome back")


## On our own system nothing else can go back to a game that still runs, or close it.
func _ask_about_what_is_behind() -> void:
	if sheet != null:
		return
	var reply: Dictionary = await client.read("/behind")
	if reply["status"] != 200 or sheet != null:
		return
	var title: String = reply["body"]["title"]
	if title.is_empty():
		title = "what is open"
	match await ask("Something is still open", title, ["Stay in Media Center", "Go back to it", "Close it"]):
		1:
			await client.write("/behind", {})
		2:
			noticed.emit("It closes now.")
			await client.write("/behind", {}, "", HTTPClient.METHOD_DELETE)


## The Home command of `media-core` starts the TV app this way when it is closed.
static func _say_how_to_start(data: String) -> void:
	var arguments: PackedStringArray = ["--data=" + data]
	if not MediaFiles.is_packaged():
		arguments = PackedStringArray(["--path", ProjectSettings.globalize_path("res://")]) + arguments
	arguments.insert(arguments.size() - 1, "--")
	var file: FileAccess = FileAccess.open(data.path_join("tv.json"), FileAccess.WRITE)
	if file != null:
		var app: Dictionary = {"program": OS.get_executable_path(), "arguments": arguments}
		file.store_string(JSON.stringify(app))


func _on_moved() -> void:
	wake()
	_look_around()
	var navigator: MediaNavigator = _view.navigator
	var is_told: bool = navigator.screen == "history" \
		and MediaNavigator.is_timeline(navigator.node(navigator.focus))
	if is_told and not navigator.event.is_empty() and navigator.event != _last_read:
		# A timeline tells the event right there. Passing by is not reading.
		var event: String = navigator.event
		await get_tree().create_timer(READING_SECONDS).timeout
		navigator = _view.navigator
		if navigator.screen != "history" or navigator.event != event:
			return
	if not (navigator.screen == "event" or is_told) or navigator.event.is_empty():
		_last_read = ""
	elif navigator.event != _last_read:
		_last_read = navigator.event
		var work: String = navigator.work
		var history: String = library.view.history_of(work)
		var revision: int = library.view.revision_of(work)
		if revision > 0:
			await client.write("/history/%s/progress" % history,
				{"revision": revision, "eventId": _last_read})
			await library.read_again(work)


## Reads what the theme shows now, and what the event on screen would start.
func _look_around() -> void:
	var navigator: MediaNavigator = _view.navigator
	library.look_at(navigator.work)
	library.look_at(str(library.view.event(navigator.event).get("playWorkId", "")))


func _on_requested(request: Dictionary) -> void:
	var action: String = request["action"]
	match action:
		"launch_selection", "play_event":
			_has_played = true
			sounds.play(ThemeSounds.PLAY)
			await launch(_launch_body(request))
		"open_sources":
			await _choose_copy(request)
		"explain_place":
			noticed.emit("The event you last read is no longer here. This is the closest one.")
		"add_sources":
			open_settings("Games and films")
		"open_store":
			open_store()
		"open_disc":
			await discs.show()
		"open_cartridges":
			await cartridges.show()
		"open_settings", "menu":
			open_settings()
		"open_system":
			await offer_to_leave()
		_:
			noticed.emit("%s will come later." % DESTINATIONS.get(action, "This"))


## Shows a sheet and returns the index of the chosen row, or -1 after Back.
func ask(title: String, text: String, rows: Array[String], shown: Callable = Callable()) -> int:
	var question: Sheet = Sheet.new(title, text, rows)
	if shown.is_valid():
		shown.call(question)
	return await show_sheet(question)


func show_sheet(new: Sheet) -> int:
	sheet = new
	sheet.wear(_view.look())
	_view.get_parent().add_child(sheet)
	var choice: int = await sheet.closed
	sheet = null
	if editor != null:
		editor.take_focus()
	elif settings != null:
		settings.take_focus()
	elif store != null:
		store.take_focus()
	else:
		_view.take_focus()
	return choice


func open_store() -> void:
	if store != null:
		return
	store = StoreScreen.new(self, _view.look())
	store.closed.connect(_close_store)
	# Below the notices.
	_view.add_sibling(store)


func _close_store() -> void:
	store.queue_free()
	store = null
	_view.take_focus()


## Returns once the editor is closed.
func open_editor() -> void:
	if editor != null:
		return
	editor = EditorScreen.new(self)
	# Settings stays open below it, and the notices above it.
	var below: Control = settings if settings != null else _view
	below.add_sibling(editor)
	_view.set_process_input(false)
	var shows_result: bool = await editor.closed
	_view.set_process_input(true)
	editor.queue_free()
	editor = null
	if shows_result and settings != null:
		_close_settings()
	elif settings == null:
		_view.take_focus()


func open_settings(page: String = "") -> void:
	if settings != null:
		return
	settings = SettingsScreen.new(self, _view.look(), page)
	settings.closed.connect(_close_settings)
	_view.add_sibling(settings)


func _close_settings() -> void:
	settings.queue_free()
	settings = null
	_view.take_focus()


func offer_to_leave() -> void:
	# There is nothing behind Media Center where it is the whole system.
	var system: Dictionary = await client.read("/computer")
	if system["status"] == 200:
		await offer_power()
		return
	if await ask("Leave Media Center?", "", ["Stay", "Close Media Center"]) == 1:
		await close()


func offer_power() -> void:
	var tasks: Array[String] = ["sleep", "restart", "turnOff"]
	var choice: int = await ask("Turn off this computer?", "", ["Stay", "Sleep", "Restart", "Turn off"])
	if choice > 0:
		await run_on_computer(tasks[choice - 1])


## Says so if it did not work.
func run_on_computer(task: String) -> bool:
	var reply: Dictionary = await client.write("/computer", {"task": task})
	if reply["status"] != 204:
		say_why(reply)
	return reply["status"] == 204


func show_sheet_of(kind: GDScript) -> void:
	await show_sheet(kind.new())


## The title that the theme has selected.
func selected() -> String:
	return _view.navigator.work


func theme_title() -> String:
	return _view.navigator.title()


## How the owner wants to see everything.
func read_display() -> void:
	var reply: Dictionary = await client.read("/choices")
	if reply["status"] == 200:
		text_scale = MediaThemeView.LARGE_TEXT if reply["body"]["largeText"] else 1.0
		reduced_motion = reply["body"]["reducedMotion"]
		sounds.volume = reply["body"]["sounds"]


## Answers the open sheet with Back, for something that somebody did just now.
func leave_sheet() -> void:
	if sheet != null:
		sheet.press("back")


## The service's own explanation of why something did not work.
func say_why(reply: Dictionary) -> void:
	var answer: Dictionary = reply["body"] if reply["body"] is Dictionary else {}
	noticed.emit(str(answer.get("message", "That did not work. Try again.")))


## Whether another program is in front.
func is_away() -> bool:
	return _away


func _launch_body(request: Dictionary) -> Dictionary:
	var body: Dictionary = {"workId": request["workId"]}
	if request.has("editionId"):
		body["editionId"] = request["editionId"]
	if request.has("returnTo"):
		var given: Dictionary = request["returnTo"]
		var place: Dictionary = given.duplicate()
		if place.get("eventId", "") == "":
			place.erase("eventId")
		if place.has("historyId"):
			place["revision"] = library.view.revision_of(str(place["workId"]))
		body["returnTo"] = place
	return body


func launch(body: Dictionary) -> void:
	var title: String = library.view.title_of(str(body["workId"]))
	# Another press is another request. A repeat of this one after a lost reply is not.
	var key: String = "%d-%d" % [Time.get_unix_time_from_system() * 1000.0, _numbers.randi()]
	var reply: Dictionary = await client.write("/launches", body, key)
	var answer: Dictionary = reply["body"] if reply["body"] is Dictionary else {}
	if reply["status"] == 202:
		match answer["state"]:
			"failed":
				noticed.emit(_why_not(title, str(answer.get("errorCode", ""))))
			"unknown":
				noticed.emit("%s may have started. Look for its window." % title)
			_:
				noticed.emit("Starting %s" % title)
				await make_way_for(answer["id"])
		return
	match answer.get("code", ""):
		"SOURCE_CHOICE":
			await _offer(body, answer["choices"], false)
		"BUSY":
			var other: String = library.view.title_of(str(answer["playing"]["workId"]))
			var text: String = "It stays open. Save there first if you need to."
			if await ask("%s is still running" % other, text, ["Go back", "Start %s" % title]) == 1:
				body["insteadOf"] = answer["playing"]["id"]
				await launch(body)
		_:
			noticed.emit("%s could not start. Try again." % title)


## The Sources button, or an event about a release that is not installed.
func _choose_copy(request: Dictionary) -> void:
	var work: String = request["workId"]
	var found: Dictionary = await client.read("/works/" + work)
	if found["status"] != 200:
		noticed.emit("The copies could not be read. Try again.")
		return
	var detail: Dictionary = found["body"]["detail"]
	var labels: Dictionary[String, String] = {}
	for edition: Dictionary in detail["editions"]:
		labels[edition["id"]] = edition["label"]
	var sources: Array = detail["sources"]
	var choices: Array = sources.map(func(source: Dictionary) -> Dictionary:
		return source.merged({"label": labels[source["editionId"]], "sourceId": source["id"]}))
	var body: Dictionary = _launch_body(request)
	body["returnTo"] = _launch_body({"workId": work, "returnTo": _view.navigator.anchor()})["returnTo"]
	await _offer(body, choices, request.has("editionId"))


func _offer(body: Dictionary, choices: Array, other_release: bool) -> void:
	var title: String = library.view.title_of(str(body["workId"]))
	var ready: Array = choices.filter(func(copy: Dictionary) -> bool: return copy["available"])
	if ready.is_empty():
		var stores: Array[String] = []
		for copy: Dictionary in choices:
			var store: String = MediaLibraryView.PROVIDER_NAMES[copy["provider"]]
			if not stores.has(store):
				stores.append(store)
		await ask("%s is not installed" % title, "You have it from: %s. Install it there, or "
			% ", ".join(stores) + "connect the drive that holds it.", ["Close"])
		return
	var rows: Array[String] = []
	for copy: Dictionary in ready:
		rows.append("%s • %s" % [copy["label"], MediaLibraryView.PROVIDER_NAMES[copy["provider"]]])
	var text: String = ""
	if other_release:
		text = "The release in this event is not installed. These are."
	var choice: int = await ask("Which copy of %s?" % title, text, rows)
	if choice < 0:
		return
	body["sourceId"] = ready[choice]["sourceId"]
	if ready.size() > 1 and not other_release:
		var always: int = await ask("Use this copy from now on?", rows[choice],
			["Just this time", "Always start this copy"])
		if always < 0:
			return
		if always == 1:
			await client.write("/preferences", {"sourceId": body["sourceId"]})
	await launch(body)


static func _why_not(title: String, code: String) -> String:
	match code:
		"NEEDS_ADMINISTRATOR":
			return "%s wants to run as administrator. Turn that off for it in Windows." % title
		"NOT_SUPPORTED":
			return "%s does not say how it starts. Start it from its store." % title
		"NO_PLAYER":
			return "No player opens %s. Settings says what works here, and why the rest doesn't." % title
		"NO_DISC":
			return "Put in the disc with %s first." % title
		"PROTECTED_DVD":
			return "%s has copy protection. Turn on Protected DVDs in Settings, under Film player." % title
		"PROTECTED_BLURAY":
			return "%s has copy protection. Turn on Protected Blu-rays in Settings, under Film player." % title
		"FILM_UNREADABLE":
			return "The player could not open %s. Is the disc clean? For a Blu-ray, the drive may not allow it." % title
		"NO_STEAM":
			return "Steam could not be opened."
		"WRONG_SYSTEM":
			return "%s is made for Windows." % title
		"NO_PROTON":
			return "%s did not start. The first time, it needs the internet to get Proton." % title
		"CARTRIDGE_CHANGED":
			return "The cartridge changed. Open Cartridges to look at it."
		"COPY_MISSING":
			return "%s is not where it was. Is its drive connected?" % title
	return "%s did not start." % title


static func _read(path: String) -> Dictionary:
	if not FileAccess.file_exists(path):
		return {}
	var value: Variant = JSON.parse_string(FileAccess.get_file_as_string(path))
	return value if value is Dictionary else {}
