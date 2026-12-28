class_name LiveHost
extends Node
## Runs a theme on the real library: starts games, asks the questions that a theme may not ask, and
## remembers what was read.

## A short message for the viewer.
signal noticed(text: String)
## Shows what stands in for a theme that cannot start.
signal failed(reason: String)

const BUILT_IN: String = "themes/stadia.theme.json"
## Long enough to read what is starting.
const NOTICE_SECONDS: float = 1.5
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
var choices: ChoiceRows = ChoiceRows.new(self)
var store_rows: StoreRows = StoreRows.new(self)
var store: StoreScreen

var _view: MediaThemeView
## The launch that this app made way for.
var _playing: String = ""
var _away: bool = false
var _last_read: String = ""
var _window_mode: Window.Mode = Window.MODE_WINDOWED
var _calm: Timer = Timer.new()
## Frames that took longer than two should, while somebody used the remote.
var _late_frames: int = 0
var _numbers: RandomNumberGenerator = RandomNumberGenerator.new()


func _init(view: MediaThemeView) -> void:
	_view = view
	add_child(client)
	add_child(library)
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
		_late_frames += 1


func _input(_event: InputEvent) -> void:
	wake()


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
	await show_theme(place)
	if _view.navigator == null:
		return
	cartridges.remember()
	discs.remember()
	await discs.follow_jobs()
	library.updated.connect(_show_library)
	client.changed.connect(_on_changed)
	_view.moved.connect(_on_moved)
	_view.requested.connect(_on_requested)
	_on_moved()
	if not library.is_complete:
		library.reload()
	await tags.follow(true)


## Remote keys go to what is in front.
func press(input: String) -> void:
	if sheet != null:
		sheet.press(input)
	elif store != null:
		store.press(input)
	else:
		_view.press(input)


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
		var directory: String = chosen["directory"]
		if _open(_read(directory.path_join("theme.json")), directory.path_join("assets")):
			theme = chosen
			break
	if theme.is_empty() and not _open(_read(MediaFiles.root().path_join(BUILT_IN)), ""):
		_view.hide()
		failed.emit("The built-in theme is damaged.")
		return
	_view.show()
	if not place.is_empty():
		_view.return_to(place)
	if not theme.is_empty():
		# One for the layout, and one to draw it.
		await get_tree().process_frame
		await get_tree().process_frame
		await client.write("/theme/works", {"id": theme["id"]})


func close() -> void:
	await client.close()
	get_tree().quit()


func _open(theme: Dictionary, assets: String) -> bool:
	if theme.is_empty():
		return false
	var old: MediaArtCache = _view.art
	_view.art = LiveArt.new(client, [assets])
	for issue: Dictionary in _view.open(theme, library.projection):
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
	elif topics.has("launch.changed"):
		_follow_game()
	if topics.has("tag.used"):
		await tags.follow()
	if topics.is_empty() or topics.has("job.changed"):
		await discs.follow_jobs()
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


## Leaves the place on the screen as it is. A game that runs keeps running behind this.
func _come_to_front() -> void:
	var window: Window = get_window()
	if window.mode == Window.MODE_MINIMIZED:
		window.mode = _window_mode
	window.grab_focus()
	noticed.emit("Welcome back")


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
	if navigator.screen != "event" or navigator.event.is_empty():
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
			await launch(_launch_body(request))
		"open_sources":
			await _choose_copy(request)
		"explain_place":
			noticed.emit("The event you last read is no longer here. This is the closest one.")
		"add_sources":
			await ask("Add your games", "List your Steam and GOG folders in this file. They show up "
				+ "here within ten minutes.\n\n" + client.data.path_join("roots.json"), ["Close"])
		"open_store":
			open_store()
		"open_disc":
			await discs.show()
		"open_cartridges":
			await cartridges.show()
		"open_settings", "menu":
			await _settings()
		"open_system":
			if await ask("Leave Media Center?", "", ["Stay", "Close Media Center"]) == 1:
				await close()
		_:
			noticed.emit("%s will come later." % DESTINATIONS.get(action, "This"))


## Shows a sheet and returns the index of the chosen row, or -1 after Back.
func ask(title: String, text: String, rows: Array[String], shown: Callable = Callable()) -> int:
	var question: Sheet = Sheet.new(title, text, rows)
	if shown.is_valid():
		shown.call(question)
	return await _show_sheet(question)


func _show_sheet(new: Sheet) -> int:
	sheet = new
	_view.get_parent().add_child(sheet)
	var choice: int = await sheet.closed
	sheet = null
	if store != null:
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


func _settings() -> void:
	var waiting: Dictionary = await client.read("/packages")
	var looks: Dictionary = await client.read("/appearance")
	if waiting["status"] != 200 or looks["status"] != 200:
		noticed.emit("The settings could not be read. Try again.")
		return
	var rows: Array[String] = []
	var acts: Array[Callable] = []
	for package: Dictionary in waiting["body"]:
		rows.append("Install %s" % package["file"])
		acts.append(_activate.bind(package))
	var installed: Array = looks["body"]["installed"]
	for theme: String in installed:
		rows.append("Use the theme %s" % theme)
		acts.append(_choose_theme.bind({"mode": "fixed", "themeId": theme, "pool": installed}))
	if installed.size() > 1:
		for mode: Array in [["startup", "at every start"], ["daily", "every day"], ["weekly", "every week"]]:
			rows.append("A different theme %s" % mode[1])
			acts.append(_choose_theme.bind({"mode": mode[0], "pool": installed}))
	var selected: String = _view.navigator.work
	if not selected.is_empty():
		rows.append("Hide %s" % library.view.title_of(selected))
		acts.append(_hide.bind(selected, true))
		var about_tags: Dictionary[String, Callable] = await tags.rows(selected)
		for row: String in about_tags:
			rows.append(row)
			acts.append(about_tags[row])
	var about_stores: Dictionary[String, Callable] = await store_rows.rows()
	for row: String in about_stores:
		rows.append(row)
		acts.append(about_stores[row])
	var about_this_computer: Dictionary[String, Callable] = await choices.rows()
	for row: String in about_this_computer:
		rows.append(row)
		acts.append(about_this_computer[row])
	rows.append("Show hidden titles")
	acts.append(_choose_hidden)
	rows.append("What works on this computer")
	acts.append(_explain)
	rows.append("Try the remote and the reader")
	acts.append(_try_devices)
	rows.append("How it runs")
	acts.append(_show_counters)
	rows.append("About Media Center")
	acts.append(_show_about)
	rows.append("Close")
	var inbox: String = "To add a theme or a game's history, put its file in %s"
	var choice: int = await ask("Settings", inbox % client.data.path_join("inbox"), rows)
	if choice >= 0 and choice < acts.size():
		await acts[choice].call()


func _hide(work: String, hidden: bool) -> void:
	var title: String = library.view.title_of(work)
	var reply: Dictionary = await client.write("/works/%s/hidden" % work, {"hidden": hidden}, "",
		HTTPClient.METHOD_PUT)
	if reply["status"] != 204:
		noticed.emit("That did not work. Try again.")
	elif hidden:
		noticed.emit("%s is hidden. Settings brings it back." % title)


func _choose_hidden() -> void:
	var reply: Dictionary = await client.read("/library?hidden=true&limit=100")
	if reply["status"] != 200:
		noticed.emit("That could not be read. Try again.")
		return
	var cards: Array = reply["body"]["cards"]
	if cards.is_empty():
		noticed.emit("Nothing is hidden.")
		return
	var titles: Array[String] = []
	for card: Dictionary in cards:
		titles.append(card["title"])
	var choice: int = await ask("Put which title back?", "", titles)
	if choice >= 0:
		await _hide(cards[choice]["id"], false)


func _explain() -> void:
	var reply: Dictionary = await client.read("/capabilities")
	if reply["status"] != 200:
		noticed.emit("That could not be read. Try again.")
		return
	var works: Array[String] = []
	# Several things often have the same reason.
	var rest: Dictionary[String, String] = {}
	for one: Dictionary in reply["body"]["capabilities"]:
		if one["status"] == "available":
			works.append(one["label"])
		else:
			var reason: String = one["reason"]
			var label: String = one["label"]
			rest[reason] = "%s, %s" % [rest[reason], label] if rest.has(reason) else label
	var text: String = "Works: %s." % ", ".join(works)
	for reason: String in rest:
		text += "\n\n%s: %s" % [rest[reason], reason]
	await ask("What works on this computer", text, ["Close"])


func _try_devices() -> void:
	var tags_view: Dictionary = await client.read("/tags")
	var has_reader: bool = tags_view["status"] == 200 and tags_view["body"]["connected"]
	var reply: Dictionary = await client.write("/tags/trial", {}, "", HTTPClient.METHOD_PUT)
	if reply["status"] != 204:
		say_why(reply)
		return
	await _show_sheet(TrialSheet.new(client, has_reader))
	await client.write("/tags/trial", {}, "", HTTPClient.METHOD_DELETE)


func _show_counters() -> void:
	var reply: Dictionary = await client.read("/diagnostics")
	if reply["status"] != 200:
		noticed.emit("That could not be read. Try again.")
		return
	var counted: Dictionary = reply["body"]
	var since: String = Time.get_datetime_string_from_unix_time(
		int(counted["since"]) + int(Time.get_time_zone_from_system()["bias"]) * 60, true)
	var parts: Array[String] = [
		"Since %s, when the background service started:" % since,
		"Started: %d. Failed: %d. Unclear: %d." % [
			counted["started"], counted["failed"], counted["unclear"]],
		"Tags tapped: %d. Times the reader's program was gone: %d." % [
			counted["taps"], counted["readerLost"]],
		"Answers: %d, of which %d took longer than a tenth of a second. At most %d waited at once." % [
			counted["answers"], counted["slowAnswers"], counted["mostWaiting"]],
		"Problems: %d. Late frames since this app was opened: %d." % [
			counted["problems"], _late_frames],
		"The log holds no titles, tags or paths: %s" % client.data.path_join("log"),
	]
	await ask("How it runs", "\n\n".join(parts), ["Close"])


func _show_about() -> void:
	await _show_sheet(AboutSheet.new())


func _choose_theme(wanted: Dictionary) -> void:
	wanted["avoidRepeat"] = true
	var reply: Dictionary = await client.write("/appearance", wanted, "", HTTPClient.METHOD_PUT)
	if reply["status"] == 204:
		await show_theme()
	else:
		noticed.emit("That theme can't be used any more.")


func _activate(package: Dictionary) -> void:
	var body: Dictionary = {"digest": package["digest"]}
	var reply: Dictionary = await client.write("/packages/activate", body)
	var answer: Dictionary = reply["body"] if reply["body"] is Dictionary else {}
	if answer.get("code", "") == "REVISION_CONFLICT":
		var text: String = "What you have read stays marked, as far as it is still there."
		if await ask("Replace the history that you have?", text, ["Keep mine", "Replace it"]) != 1:
			return
		body["expectedRevision"] = int(answer["activeRevision"])
		reply = await client.write("/packages/activate", body)
		answer = reply["body"] if reply["body"] is Dictionary else {}
	if reply["status"] != 200:
		var reason: String = answer.get("message", "The library service did not answer.")
		await ask("%s was not installed" % package["file"], reason, ["Close"])
	elif answer.has("themeId"):
		await show_theme()
	else:
		noticed.emit("The history is installed.")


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
		"NO_STEAM":
			return "Steam could not be opened."
		"WRONG_SYSTEM":
			return "%s is made for Windows." % title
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
