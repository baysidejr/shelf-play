class_name TagSheets
extends RefCounted
## Everything about tags that needs the owner: pairing one, and what a tap could not decide by itself.
## The service starts a paired title without any of this.

var _host: LiveHost
## The title that waits for its tag, and the sheet that says so.
var _pairing: Dictionary = {}
var _waiting: Sheet


func _init(host: LiveHost) -> void:
	_host = host


## Shows what the last tap led to. One from before this app was open has started its title already.
func follow(is_new: bool = false) -> void:
	var reply: Dictionary = await _host.client.write("/tags/news", {})
	if reply["status"] != 200 or reply["body"] == null:
		return
	var news: Dictionary = reply["body"]
	var title: String = news["title"] if news["title"] != null else ""
	if _host.sheet is TrialSheet:
		var trial: TrialSheet = _host.sheet
		trial.hear(news)
		return
	match news["kind"]:
		"paired":
			_stop_waiting()
			_host.noticed.emit("That tag starts %s now." % title)
		"taken":
			await _replace(title)
		"unusable":
			_host.noticed.emit("That tag can't be used. It needs a number of its own, and nothing written on it.")
		"unknown":
			if not _host.is_away():
				_host.noticed.emit("No title belongs to that tag yet. Settings pairs it with one.")
		"started":
			if not is_new:
				_host.noticed.emit("Starting %s" % title)
				await _host.make_way_for(news["launch"]["id"])
		"failed":
			var launch: Dictionary = news["launch"]
			_host.noticed.emit(LiveHost._why_not(title, str(launch.get("errorCode", ""))))
		"choose":
			_host.leave_sheet()
			await _host.launch(_request(news))
		"busy":
			await _switch(news, title)


## Rows for Settings about the selected title.
func rows(work: String) -> Array[SettingsRow]:
	var found: Array[SettingsRow] = []
	var reply: Dictionary = await _host.client.read("/tags")
	if reply["status"] != 200:
		return found
	var title: String = _host.library.view.title_of(work)
	var tags: Dictionary = reply["body"]
	if tags["connected"]:
		found.append(SettingsRow.new("Pair a tag with %s" % title, _pair.bind(work),
			"Hold it to the reader, and it starts this title from then on"))
	for one: Dictionary in tags["titles"]:
		if one["workId"] == work:
			found.append(SettingsRow.new("Forget the tags of %s" % title, _forget.bind(work),
				"They start nothing any more"))
	return found


func _pair(work: String) -> void:
	var reply: Dictionary = await _host.client.write(
		"/tags/pairing", {"workId": work}, "", HTTPClient.METHOD_PUT)
	if reply["status"] != 204:
		_host.say_why(reply)
		return
	_pairing = {"title": _host.library.view.title_of(work)}
	await _host.ask("Hold a tag to the reader", "It will start %s from then on, also when this app is closed."
		% _pairing["title"], ["Cancel"], func(sheet: Sheet) -> void: _waiting = sheet)
	if _waiting != null:
		_waiting = null
		await _host.client.write("/tags/pairing", {}, "", HTTPClient.METHOD_DELETE)


func _stop_waiting() -> void:
	if _waiting != null:
		_waiting = null
		_host.leave_sheet()


func _replace(title: String) -> void:
	_stop_waiting()
	var wanted: String = _pairing.get("title", "")
	var text: String = "It starts %s now." % title
	if await _host.ask("Use this tag for %s?" % wanted, text, ["Leave it as it is", "Use it"]) != 1:
		await _host.client.write("/tags/pairing", {}, "", HTTPClient.METHOD_DELETE)
		return
	var reply: Dictionary = await _host.client.write("/tags/pairing", {})
	if reply["status"] == 204:
		_host.noticed.emit("That tag starts %s now." % wanted)
	else:
		_host.say_why(reply)


func _forget(work: String) -> void:
	var reply: Dictionary = await _host.client.write(
		"/works/%s/tags" % work, {}, "", HTTPClient.METHOD_DELETE)
	if reply["status"] == 204:
		_host.noticed.emit("Its tags start nothing any more.")
	else:
		_host.say_why(reply)


## EC-4: another case during a film or game only asks, and what is being played goes on.
func _switch(news: Dictionary, title: String) -> void:
	_host.leave_sheet()
	var playing: Dictionary = news["launch"]
	var other: String = _host.library.view.title_of(str(playing["workId"]))
	var choice: int = await _host.ask("Start %s instead?" % title,
		"%s is still open, and stays open behind it. Save there first if you need to." % other,
		["Go on with %s" % other, "Start %s" % title])
	if choice == 1:
		var request: Dictionary = _request(news)
		request["insteadOf"] = playing["id"]
		await _host.launch(request)
	else:
		await _host.make_way_for(playing["id"])


static func _request(news: Dictionary) -> Dictionary:
	var target: Dictionary = news["target"]
	var request: Dictionary = {"workId": target["workId"]}
	if target["sourceId"] != null:
		request["sourceId"] = target["sourceId"]
	return request
