class_name TimelinesPage
extends SettingsPage
## The histories of games: what people share, what Claude writes when somebody asks, and files.

## How things stood before the last news.
var _before: Array = []


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var view: Dictionary = await _read("/timelines")
	if not view.is_empty():
		result.append_array(_rows_of_claude(view))
		result.append_array(_rows_of_collection(view["collection"]))
	var choices: Dictionary = await _read("/choices")
	if not choices.is_empty():
		var on: bool = choices["timelinePictures"]
		result.append(SettingsRow.switch("Look for pictures", on, _look_for_pictures.bind(not on),
			"For each event, from its sources and the stores"))
	result.append_array(await _host.packages.rows("history"))
	result.append(_host.packages.help("history", "Add a timeline from a file"))
	return result


func _rows_of_claude(view: Dictionary) -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	result.append_array(_selected(view))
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
		result.append(SettingsRow.new("Write timelines for all games", _write_all,
			"Every game that has none. You pay Anthropic for each one.", "%d games" % view["without"]))
	return result


## The timelines that people share. The service also gets them by itself.
func _rows_of_collection(collection: Dictionary) -> Array[SettingsRow]:
	var count: int = collection["inUse"]
	var hint: String = "Gets new and corrected ones for your games, for free"
	if collection["state"] == "silent":
		hint = "The last try did not work. Is this computer online?"
	var result: Array[SettingsRow] = [
		SettingsRow.new("Check for shared timelines", _check, hint, "" if count == 0 else _games(count))]
	var mine: Array = collection["own"]
	var own: int = mine.size()
	if own > 1:
		result.append(SettingsRow.new("Share all your timelines", _share.bind(null, "%d timelines" % own),
			"So that nobody has to pay for them again", _games(own)))
	return result


func _look_for_pictures(wanted: bool) -> void:
	await _choose({"timelinePictures": wanted}, "Pictures for your timelines show up one after another now."
		if wanted else "Nobody is asked for pictures any more. The ones that are there stay.")


func _check() -> void:
	var reply: Dictionary = await _host.client.write("/collection", {})
	if reply["status"] != 200:
		_host.say_why(reply)
		return
	var added: int = reply["body"]["added"]
	var updated: int = reply["body"]["updated"]
	var news: Array[String] = []
	if added > 0:
		news.append("New timelines: %d." % added)
	if updated > 0:
		news.append("Corrected timelines: %d." % updated)
	_host.noticed.emit("There is nothing new for your games." if news.is_empty() else " ".join(news))


## Puts the shared timeline in the place of another one, or on a game with the same title.
func _take(work: String, title: String) -> void:
	var history: Dictionary = await _host.client.read("/works/%s/history" % work)
	if history["status"] != 200:
		_host.say_why(history)
		return
	var revision: int = 0 if history["body"] == null else int(history["body"]["revision"])
	var text: String = "It replaces the one that you have. What you have read stays marked, as far as it is still there."
	if revision == 0:
		text = "It was shared for a game with the same title. If that is another game or a remake, ask Claude for one."
	if await _host.ask("Use the shared timeline of %s?" % title, text, ["Use it", "Not now"]) != 0:
		return
	var body: Dictionary = {} if revision == 0 else {"expectedRevision": revision}
	var reply: Dictionary = await _host.client.write("/collection/timelines/%s" % work, body)
	if reply["status"] == 204:
		_host.noticed.emit("%s has the shared timeline now." % title)
	else:
		_host.say_why(reply)


## `work` is null for all that nobody has shared. `what` names them.
func _share(work: Variant, what: String) -> void:
	if not await _has_key("github"):
		await ServicesPage.new(_host).set_up("github")
		if not await _has_key("github"):
			return
	var text: String = ("Everybody can read and use it then, for any purpose, and that can't be taken back. "
		+ "Your GitHub name stands next to it.\n\nIt holds the game, the events and their sources, "
		+ "and nothing else from this computer.")
	if await _host.ask("Share %s with everybody?" % what, text, ["Not now", "Share"]) != 1:
		return
	var reply: Dictionary = await _host.client.write("/collection/timelines", {"workId": work})
	if reply["status"] != 200:
		_host.say_why(reply)
	elif reply["body"]["waits"]:
		_host.noticed.emit("Thank you. Others get it once somebody has looked at it on GitHub.")
	else:
		_host.noticed.emit("Thank you. Others can get it in a few minutes.")


func _has_key(service: String) -> bool:
	var reply: Dictionary = await _host.client.read("/keys")
	if reply["status"] != 200:
		return false
	var keys: Array = reply["body"]
	return keys.any(func(key: Dictionary) -> bool:
		return key["name"] == service and key["state"] != "missing")


## The rows for the game that is selected. None for a film, or while Claude is at it.
func rows_for_selected() -> Array[SettingsRow]:
	var view: Dictionary = await _read("/timelines")
	var none: Array[SettingsRow] = []
	return none if view.is_empty() else _selected(view)


func _selected(view: Dictionary) -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var work: String = _host.selected()
	if not _host.library.view.is_game(work):
		return result
	for timeline: Dictionary in view["timelines"]:
		if timeline["workId"] == work:
			return result
	var title: String = _host.library.view.title_of(work)
	var has_one: bool = not _host.library.view.history_of(work).is_empty()
	var collection: Dictionary = view["collection"]
	if work in collection["offered"]:
		result.append(SettingsRow.new("Use the shared timeline of %s" % title, _take.bind(work, title),
			"Somebody has shared one, so it is free"))
	if work in collection["own"]:
		result.append(SettingsRow.new("Share the timeline of %s" % title,
			_share.bind(work, "the timeline of %s" % title), "So that nobody has to pay for it again"))
	result.append(SettingsRow.new("Write %s timeline of %s" % ["a new" if has_one else "the", title],
		_write.bind(work, title, view), "Claude looks for its history on the web"))
	return result


## Somebody can have shared it since the last look. Says whether the game has a history after all.
func _came_for_free(work: String, title: String) -> bool:
	if not _host.library.view.history_of(work).is_empty():
		return false
	await _host.client.write("/collection", {})
	var history: Dictionary = await _host.client.read("/works/%s/history" % work)
	if history["status"] != 200 or history["body"] == null:
		return false
	_host.noticed.emit("Somebody has shared the timeline of %s, so it is free. It is there now." % title)
	return true


func _write(work: String, title: String, view: Dictionary) -> void:
	if await _came_for_free(work, title):
		return
	if not view["ready"] and not await _get_key():
		return
	var text: String = "Claude searches the web and writes a draft. You read it before it counts.\n\n%s" % (
		_price(view, 1))
	if await _host.ask("Write a timeline of %s?" % title, text, ["Write it", "Not now"]) == 0:
		await _ask_claude(work, "Claude writes about %s. This takes a few minutes." % title)


func _write_all() -> void:
	await _host.client.write("/collection", {})
	var view: Dictionary = await _read("/timelines")
	if view.is_empty():
		return
	if view["without"] == 0:
		_host.noticed.emit("Somebody has shared all of them, so they are free. They are there now.")
		return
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


static func _games(count: int) -> String:
	return "1 game" if count == 1 else "%d games" % count


static func _money(cents: float) -> String:
	return "%d cents" % ceili(cents) if cents < 100.0 else "$%.2f" % (cents / 100.0)
