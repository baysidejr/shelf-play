class_name DiscSheets
extends RefCounted
## What to do with the disc in a drive.

const MODES: Array[String] = ["film", "disc"]
const ACTIVE: Array[String] = ["queued", "probing", "running", "verifying", "publishing"]
const KINDS: Dictionary[String, String] = {"dvd": "DVD", "bluray": "Blu-ray"}

var _host: LiveHost
## The discs that were in a drive, by their ID.
var _known: Dictionary[String, bool] = {}
## What is being saved, or ended and was not cleared away yet.
var _jobs: Array = []
var _numbers: RandomNumberGenerator = RandomNumberGenerator.new()


func _init(host: LiveHost) -> void:
	_host = host


## A disc that was in at the start is no news.
func remember() -> void:
	_known = {}
	for drive: Dictionary in _drives():
		if drive["film"] != null:
			_known[drive["id"]] = true


## Shows a film that was just put in.
func follow() -> void:
	var before: Dictionary[String, bool] = _known
	remember()
	if _host.sheet != null or _host.is_away():
		return
	for drive: Dictionary in _drives():
		if drive["film"] != null and not before.has(drive["id"]):
			var film: Dictionary = drive["film"]
			var kind: String = KINDS[film["kind"]]
			var text: String = ("The %s is ready. Its menu works with the directions and Ok. Play pauses the film, and " +
				"Menu brings the menu back.") % kind
			if await _host.ask(film["title"], text, ["Play", "Not now"]) == 0:
				await _play(drive)
			return


## Says how saving a disc ended, once.
func follow_jobs() -> void:
	var before: Array = _jobs
	var reply: Dictionary = await _host.client.read("/jobs")
	if reply["status"] != 200:
		return
	_jobs = reply["body"]
	for job: Dictionary in _jobs:
		var was_active: bool = before.any(func(old: Dictionary) -> bool:
			return old["id"] == job["id"] and old["state"] in ACTIVE)
		if was_active and not job["state"] in ACTIVE:
			_host.noticed.emit(_ending(job))


func show() -> void:
	# A drive can have been plugged in just now.
	await _host.client.write("/devices/look", {})
	await _host.library.reload()
	await follow_jobs()
	var rows: Array[String] = []
	var acts: Array[Callable] = []
	var notes: Array[String] = []
	for drive: Dictionary in _drives():
		var job: Dictionary = _job_in(drive)
		if not job.is_empty():
			rows.append(_progress(job))
			acts.append(_cancel.bind(job))
			continue
		if drive["film"] != null:
			rows.append("Play %s" % drive["film"]["title"])
			acts.append(_play.bind(drive))
			rows.append("Save %s on this computer" % drive["film"]["title"])
			acts.append(_save.bind(drive))
		elif drive["hasDisc"]:
			notes.append("The disc in %s has no film on it." % drive["name"])
		if drive["hasDisc"]:
			rows.append("Eject %s" % drive["name"])
			acts.append(_eject.bind(drive))
	for job: Dictionary in _jobs:
		if not job["state"] in ACTIVE:
			notes.append(_ending(job))
			rows.append("Clear the note about %s" % job["title"])
			acts.append(_clear.bind(job))
	if _drives().is_empty():
		notes.append("There is no disc drive on this computer. The films that you saved are under Movies.")
	elif rows.is_empty():
		notes.append("Put in a DVD or a Blu-ray.")
	rows.append("Close")
	var choice: int = await _host.ask("Disc", "\n".join(notes), rows)
	if choice >= 0 and choice < acts.size():
		await acts[choice].call()


func _play(drive: Dictionary) -> void:
	var reply: Dictionary = await _host.client.write("/devices/%s/film" % drive["id"], {})
	if reply["status"] != 200:
		_host.say_why(reply)
		return
	# The title can be new, and its name shows up in what comes next.
	await _host.library.reload()
	var film: Dictionary = reply["body"]
	await _host.launch({"workId": film["workId"], "sourceId": film["sourceId"]})


func _save(drive: Dictionary) -> void:
	var reply: Dictionary = await _host.client.read("/devices/%s/backup" % drive["id"])
	if reply["status"] != 200:
		var answer: Dictionary = reply["body"] if reply["body"] is Dictionary else {}
		var why: String = answer.get("message", "")
		await _host.ask("This disc can't be saved now", why, ["Close"])
		return
	var plan: Dictionary = reply["body"]
	var mode: int = await _host.ask("What do you want to save?", "", [
		"The main film, as one video file", "The whole disc, with its menus and extras"])
	if mode < 0:
		return
	var places: Array = plan["destinations"]
	var place: int = 0
	if places.size() > 1:
		var names: Array[String] = []
		for one: Dictionary in places:
			names.append("%s%s" % [one["name"], _room(one)])
		place = await _host.ask("Where?", "", names)
		if place < 0:
			return
	var text: String = ("The %s in %s goes into the folder %s%s. %s It can take an hour or more, and the disc "
		% [KINDS[drive["film"]["kind"]], drive["name"], places[place]["name"], _room(places[place]),
			"The film needs less than %s." % _size(plan["bytes"]) if mode == 0
			else "It needs about %s." % _size(plan["bytes"])]
		+ "has to stay in. Save only discs that you may copy.")
	if mode == 1:
		text += " MakeMKV takes the copy protection away, so that other players can open the copy."
	if await _host.ask("Save %s?" % plan["title"], text, ["Not now", "Save it"]) != 1:
		return
	var key: String = "%d-%d" % [Time.get_unix_time_from_system() * 1000.0, _numbers.randi()]
	reply = await _host.client.write("/backups", {"discId": drive["id"], "mode": MODES[mode],
		"destination": places[place]["name"]}, key)
	if reply["status"] == 202:
		_host.noticed.emit("Saving %s. Disc shows how far it is." % plan["title"])
		await follow_jobs()
	else:
		_host.say_why(reply)


func _cancel(job: Dictionary) -> void:
	var text: String = "What was saved so far is deleted."
	if await _host.ask("Stop saving %s?" % job["title"], text, ["Go on", "Stop"]) == 1:
		var reply: Dictionary = await _host.client.write("/jobs/%s/cancel" % job["id"], {})
		if reply["status"] != 204:
			_host.say_why(reply)


## Takes the leftovers of a copy that did not work with it. A film that was saved stays.
func _clear(job: Dictionary) -> void:
	var reply: Dictionary = await _host.client.write(
		"/jobs/%s" % job["id"], {}, "", HTTPClient.METHOD_DELETE)
	if reply["status"] != 204:
		_host.say_why(reply)


func _job_in(drive: Dictionary) -> Dictionary:
	for job: Dictionary in _jobs:
		if job["drive"] == drive["name"] and job["state"] in ACTIVE:
			return job
	return {}


static func _progress(job: Dictionary) -> String:
	match job["state"]:
		"running":
			if job["percent"] != null:
				return "Saving %s: %d%%" % [job["title"], job["percent"]]
		"verifying", "publishing":
			return "Saving %s: checking the copy" % job["title"]
	return "Saving %s" % job["title"]


static func _ending(job: Dictionary) -> String:
	match job["state"]:
		"completed":
			return "%s is saved. You find it under Movies." % job["title"]
		"cancelled":
			return "%s was not saved." % job["title"]
	return "%s was not saved. %s" % [job["title"], job["reason"]]


static func _room(place: Dictionary) -> String:
	return "" if place["freeBytes"] == null else ", with %s free" % _size(place["freeBytes"])


static func _size(bytes: float) -> String:
	return "%.1f GB" % (bytes / 1e9)


func _eject(drive: Dictionary) -> void:
	_host.noticed.emit("Opening %s." % drive["name"])
	var reply: Dictionary = await _host.client.write("/devices/%s/eject" % drive["id"], {})
	if reply["status"] != 204:
		_host.say_why(reply)


func _drives() -> Array:
	return _host.library.devices["discDrives"]
