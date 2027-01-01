class_name CartridgeSheets
extends RefCounted
## Everything about cartridges that needs the owner: playing one, approving one and letting go of it.

const PROMISE: String = ("This writes a small file, cartridge.json, on the drive. From then on Media Center "
	+ "starts only this game from it, and asks you again if the game or its program changes.")

var _host: LiveHost
## The titles of the cartridges that were ready, by the ID of their drive.
var _ready: Dictionary[String, String] = {}
## The drive that the owner is approving. It was connected all along, so it gets no sheet of its own.
var _approving: String = ""
## The sheet that offers to play the cartridge in `_offered`.
var _offer: Sheet
var _offered: String = ""
## Whether a game is on its way to a drive, as far as somebody here knows.
var _copies: bool = false


func _init(host: LiveHost) -> void:
	_host = host


## What is connected at the start is no news.
func remember() -> void:
	_ready = _titles()


## Shows a cartridge that was just connected, and says so when one goes away.
func follow() -> void:
	var before: Dictionary[String, String] = _ready
	remember()
	for id: String in before:
		if not _ready.has(id):
			_host.noticed.emit("%s is not connected any more." % before[id])
			if _offer != null and _offered == id:
				_offer.close(-1)
	if _copies:
		await _follow_copy()
	if _host.sheet != null or _host.is_away():
		return
	for drive: Dictionary in _drives():
		var is_new: bool = _ready.has(drive["id"]) and not before.has(drive["id"])
		if is_new and drive["id"] != _approving:
			var title: String = _ready[drive["id"]]
			_offered = drive["id"]
			var choice: int = await _host.ask(title, "The cartridge is connected.", ["Play", "Not now"],
				func(sheet: Sheet) -> void: _offer = sheet)
			_offer = null
			if choice == 0:
				await _play(drive)
			return


func show() -> void:
	await _host.client.write("/devices/look", {})
	await _host.library.reload()
	var rows: Array[String] = []
	var acts: Array[Callable] = []
	var reviews: Array[String] = []
	var copies: Dictionary = await _read_copies()
	var current: Variant = copies.get("current")
	var is_copying: bool = current != null and current["state"] == "running"
	_copies = _copies or is_copying
	if is_copying:
		rows.append("Copying %s to %s: %d%%" % [current["title"], current["drive"], current["percent"]])
		acts.append(_stop_copy.bind(current))
	for drive: Dictionary in _drives():
		var name: String = drive["name"]
		match drive["state"]:
			"ready":
				var title: String = drive["cartridge"]["title"]
				rows.append("Play %s" % title)
				acts.append(_play.bind(drive))
				rows.append("Unplug %s" % name)
				acts.append(_eject.bind(drive))
				rows.append("Stop trusting %s" % name)
				acts.append(_forget.bind(drive))
			"needs-review":
				reviews.append("%s: %s" % [name, drive["reason"]])
				rows.append("Look at %s" % name)
				acts.append(_choose_game.bind(drive))
				rows.append("Unplug %s" % name)
				acts.append(_eject.bind(drive))
			_:
				rows.append("Make %s a cartridge" % name)
				acts.append(_choose_game.bind(drive))
				if not is_copying and not (copies.get("games", []) as Array).is_empty():
					rows.append("Copy a game to %s" % name)
					acts.append(_copy_game.bind(drive, copies["games"]))
	var text: String = "\n".join(reviews)
	if rows.is_empty():
		text = "Connect a drive with a game on it, and open this again."
	rows.append("Close")
	var choice: int = await _host.ask("Cartridges", text, rows)
	if choice >= 0 and choice < acts.size():
		await acts[choice].call()


func _play(drive: Dictionary) -> void:
	var cartridge: Dictionary = drive["cartridge"]
	await _host.launch({"workId": cartridge["workId"], "sourceId": cartridge["sourceId"]})


func _choose_game(drive: Dictionary) -> void:
	var reply: Dictionary = await _host.client.read("/devices/%s/games" % drive["id"])
	if reply["status"] != 200:
		_host.say_why(reply)
		return
	var games: Array = reply["body"]
	var titles: Array[String] = []
	for game: Dictionary in games:
		titles.append(game["title"])
	if titles.is_empty():
		await _host.ask("No game was found on %s" % drive["name"], "Media Center knows games that GOG "
			+ "installed, and folders with one program in them. They can be at the top of the drive or in a "
			+ "folder called Games.", ["Close"])
		return
	var choice: int = await _host.ask("Which game is on this cartridge?", "", titles)
	if choice < 0:
		return
	var game: Dictionary = games[choice]
	var body: Dictionary = {"driveId": drive["id"], "gameId": game["id"]}
	if game["workId"] != null:
		body["workId"] = game["workId"]
	elif game["alike"] != null:
		var same: int = await _host.ask("Is it the %s in your library?" % game["alike"]["title"],
			"Then this copy joins the ones that you have.", ["Yes, the same game", "No, another one"])
		if same < 0:
			return
		if same == 0:
			body["workId"] = game["alike"]["workId"]
	var question: String = "Trust %s to start %s?" % [drive["name"], game["title"]]
	if await _host.ask(question, PROMISE, ["Not now", "Make it a cartridge"]) != 1:
		return
	_approving = drive["id"]
	reply = await _host.client.write("/registrations", body)
	if reply["status"] == 204:
		await _host.library.reload()
		remember()
		_host.noticed.emit("%s is ready to play from %s." % [game["title"], drive["name"]])
	else:
		_host.say_why(reply)
	_approving = ""


func _read_copies() -> Dictionary:
	var reply: Dictionary = await _host.client.read("/copies")
	return reply["body"] if reply["status"] == 200 else {}


## GOG sells its games without copy protection, so a cartridge can hold all of one.
func _copy_game(drive: Dictionary, games: Array) -> void:
	var titles: Array[String] = []
	for game: Dictionary in games:
		titles.append(game["title"])
	var choice: int = await _host.ask("Which game goes on %s?" % drive["name"],
		"Your GOG games that are on this computer. What is on the drive stays.", titles)
	if choice < 0:
		return
	var question: String = "Make %s a cartridge with %s?" % [drive["name"], titles[choice]]
	var text: String = "This copies the whole game. " + PROMISE
	if await _host.ask(question, text, ["Not now", "Copy it"]) != 1:
		return
	var reply: Dictionary = await _host.client.write(
		"/copies", {"driveId": drive["id"], "gameId": games[choice]["id"]})
	if reply["status"] == 202:
		_copies = true
		_host.noticed.emit("Copying %s. Cartridges shows how far it is." % titles[choice])
	else:
		_host.say_why(reply)


func _stop_copy(copy: Dictionary) -> void:
	var question: String = "Stop copying %s?" % copy["title"]
	if await _host.ask(question, "Nothing of it stays on %s." % copy["drive"], ["Go on", "Stop"]) == 1:
		await _host.client.write("/copies", {}, "", HTTPClient.METHOD_DELETE)


## A game that arrived is a cartridge then, and shows itself. Only the rest needs words.
func _follow_copy() -> void:
	var current: Variant = (await _read_copies()).get("current")
	if current != null and current["state"] == "running":
		return
	_copies = false
	if current != null and current["state"] == "failed":
		_host.noticed.emit("%s is not on %s. %s" % [current["title"], current["drive"], current["reason"]])
	await _host.client.write("/copies", {}, "", HTTPClient.METHOD_DELETE)


func _eject(drive: Dictionary) -> void:
	_host.noticed.emit("Letting go of %s." % drive["name"])
	var reply: Dictionary = await _host.client.write("/devices/%s/eject" % drive["id"], {})
	if reply["status"] == 204:
		_ready.erase(drive["id"])
		_host.noticed.emit("You can unplug %s now." % drive["name"])
	else:
		_host.say_why(reply)


func _forget(drive: Dictionary) -> void:
	var text: String = "Its game stays in your library, and nothing on the drive is deleted."
	if await _host.ask("Stop trusting %s?" % drive["name"], text, ["Keep it", "Stop trusting it"]) != 1:
		return
	_ready.erase(drive["id"])
	var reply: Dictionary = await _host.client.write(
		"/registrations/%s" % drive["cartridge"]["id"], {}, "", HTTPClient.METHOD_DELETE)
	if reply["status"] != 204:
		_host.say_why(reply)


func _drives() -> Array:
	return _host.library.devices["drives"]


func _titles() -> Dictionary[String, String]:
	var titles: Dictionary[String, String] = {}
	for drive: Dictionary in _drives():
		if drive["state"] == "ready":
			titles[drive["id"]] = drive["cartridge"]["title"]
	return titles
