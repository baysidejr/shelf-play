class_name TimelinesPage
extends SettingsPage
## The histories of games: what Claude writes when somebody asks, and files from elsewhere.

## How things stood before the last news.
var _before: Array = []


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var view: Dictionary = await _read("/timelines")
	if not view.is_empty():
		result.append_array(_rows_of_claude(view))
	result.append_array(await _host.packages.rows("history"))
	result.append(_host.packages.help("history", "Add a timeline from a file"))
	return result


func _rows_of_claude(view: Dictionary) -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var row: SettingsRow = _selected(view)
	if row != null:
		result.append(row)
	var drafts: Array[Dictionary] = []
	for timeline: Dictionary in view["timelines"]:
		var title: String = timeline["title"]
		match timeline["state"]:
			"writing":
				result.append(SettingsRow.new(title, _stop.bind(title),
					"Claude reads about it on the web. This takes a few minutes.", "Writing"))
			"waiting":
				result.append(SettingsRow.new(title, _stop.bind(title), "It is one of the next", "Waiting"))
			"draft":
				drafts.append(timeline)
				result.append(SettingsRow.new("Read the timeline of %s" % title, read.bind(timeline),
					"Then keep it, or throw it away", "%d events" % timeline["events"]))
			"failed":
				result.append(SettingsRow.new(title, _after_failure.bind(timeline, view),
					str(timeline["reason"]), "Not written"))
	if drafts.size() > 1:
		result.append(SettingsRow.new("Keep all %d timelines" % drafts.size(), _keep_all.bind(drafts),
			"Without reading them first"))
	if view["without"] > 1:
		result.append(SettingsRow.new("Write timelines for all games", _write_all.bind(view),
			"Every game that has none. You pay Anthropic for each one.", "%d games" % view["without"]))
	return result


## The row for the game that is selected, or null when that is a film or Claude is at it.
func row_for_selected() -> SettingsRow:
	var view: Dictionary = await _read("/timelines")
	return null if view.is_empty() else _selected(view)


func _selected(view: Dictionary) -> SettingsRow:
	var work: String = _host.selected()
	if not _host.library.view.is_game(work):
		return null
	for timeline: Dictionary in view["timelines"]:
		if timeline["workId"] == work:
			return null
	var title: String = _host.library.view.title_of(work)
	var has_one: bool = not _host.library.view.history_of(work).is_empty()
	return SettingsRow.new("Write %s timeline of %s" % ["a new" if has_one else "the", title],
		_write.bind(work, title, view), "Claude looks for its history on the web")


func _write(work: String, title: String, view: Dictionary) -> void:
	if not view["ready"] and not await _get_key():
		return
	var text: String = "Claude searches the web and writes a draft. You read it before it counts.\n\n%s" % (
		_price(view, 1))
	if await _host.ask("Write a timeline of %s?" % title, text, ["Write it", "Not now"]) == 0:
		await _ask_claude(work, "Claude writes about %s. This takes a few minutes." % title)


func _write_all(view: Dictionary) -> void:
	if not view["ready"] and not await _get_key():
		return
	var count: int = view["without"]
	var text: String = "Claude takes them one after another, a few minutes for each. You can stop it here.\n\n%s" % (
		_price(view, count))
	if await _host.ask("Write timelines for %d games?" % count, text,
		["Not now", "Write %d timelines" % count]) == 1:
		await _ask_claude(null, "Claude writes %d timelines, one after another." % count)


func _ask_claude(work: Variant, done: String) -> void:
	var reply: Dictionary = await _host.client.write("/timelines", {"workId": work})
	if reply["status"] == 200:
		_before = reply["body"]["timelines"]
		_host.noticed.emit(done)
	else:
		_host.say_why(reply)


func _get_key() -> bool:
	var services: ServicesPage = ServicesPage.new(_host)
	await services.set_up("anthropic")
	return bool((await _read("/timelines")).get("ready", false))


func _stop(title: String) -> void:
	var text: String = "The ones that wait are not written either. Anthropic can still charge for what was read so far."
	if await _host.ask("Stop writing about %s?" % title, text, ["Go on", "Stop"]) == 1:
		var reply: Dictionary = await _host.client.write("/timelines", {}, "", HTTPClient.METHOD_DELETE)
		if reply["status"] != 204:
			_host.say_why(reply)


func _after_failure(timeline: Dictionary, view: Dictionary) -> void:
	var title: String = timeline["title"]
	match await _host.ask("There is no timeline of %s" % title, str(timeline["reason"]),
		["Try again", "Clear this note"]):
		0:
			await _write(str(timeline["workId"]), title, view)
		1:
			await _forget(timeline)


func _forget(timeline: Dictionary) -> bool:
	var reply: Dictionary = await _host.client.write(
		"/timelines/%s" % timeline["workId"], {}, "", HTTPClient.METHOD_DELETE)
	if reply["status"] != 204:
		_host.say_why(reply)
	return reply["status"] == 204


func read(timeline: Dictionary) -> void:
	var draft: Dictionary = await _read("/timelines/%s" % timeline["workId"])
	if draft.is_empty():
		_host.noticed.emit("That draft can't be read.")
		return
	_host.settings.show_guest(DraftPage.new(_host, timeline, draft), str(draft["view"]["title"]))


## Makes a draft the history of its game, after asking when there is one already.
func keep(timeline: Dictionary, replaces: Variant) -> bool:
	var body: Dictionary = {}
	if replaces != null:
		var text: String = "What you have read stays marked, as far as it is still there."
		if await _host.ask("Replace the timeline of %s?" % timeline["title"], text,
			["Keep the old one", "Replace it"]) != 1:
			return false
		body["expectedRevision"] = int(replaces)
	var reply: Dictionary = await _host.client.write("/timelines/%s/keep" % timeline["workId"], body)
	if reply["status"] != 204:
		_host.say_why(reply)
	return reply["status"] == 204


func throw_away(timeline: Dictionary) -> bool:
	if await _host.ask("Throw this timeline away?", "You paid for it. Writing another one costs again.",
		["Go back", "Throw it away"]) != 1:
		return false
	return await _forget(timeline)


func _keep_all(drafts: Array[Dictionary]) -> void:
	var kept: int = 0
	for timeline: Dictionary in drafts:
		# One that would replace another waits for an answer of its own.
		var draft: Dictionary = await _read("/timelines/%s" % timeline["workId"])
		if not draft.is_empty() and draft["replaces"] == null and await keep(timeline, null):
			kept += 1
	_host.noticed.emit("%d of %d timelines are on your shelves now." % [kept, drafts.size()])


## Says when one is ready, or why there is none.
func follow() -> void:
	var view: Dictionary = await _read("/timelines")
	if view.is_empty():
		return
	var before: Array = _before
	_before = view["timelines"]
	for timeline: Dictionary in _before:
		var was_open: bool = before.any(func(old: Dictionary) -> bool:
			return old["workId"] == timeline["workId"] and old["state"] in ["waiting", "writing"])
		if was_open and timeline["state"] == "draft":
			_host.noticed.emit("The timeline of %s is ready to read in Settings." % timeline["title"])
		elif was_open and timeline["state"] == "failed":
			_host.noticed.emit("No timeline of %s. %s" % [timeline["title"], timeline["reason"]])


static func _price(view: Dictionary, count: int) -> String:
	if view["answers"] == 0:
		return ("Anthropic charges you for it. The first one shows about how much." if count == 1
			else "Anthropic charges you for each one. Write a single one first to see about how much.")
	var each: float = float(view["cents"]) / float(view["answers"])
	var text: String = "So far, one cost about %s at Anthropic." % _money(each)
	return text if count == 1 else "%s All %d would be about %s." % [text, count, _money(each * count)]


static func _money(cents: float) -> String:
	return "%d cents" % ceili(cents) if cents < 100.0 else "$%.2f" % (cents / 100.0)
