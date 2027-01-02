class_name Installs
extends RefCounted
## Gets games from the owner's accounts, and tells how far they are.

const AGAIN: float = 2.0
## While somebody plays something else.
const AGAIN_BEHIND: float = 15.0

var _host: LiveHost
var _is_following: bool = false
var _again: bool = false
## What happened at the last look, by store and number.
var _before: Dictionary[String, Dictionary] = {}


func _init(host: LiveHost) -> void:
	_host = host


## Asks where to get a game that is not installed. Returns false when no account has it.
func offer(work: String, title: String) -> bool:
	var reply: Dictionary = await _host.client.read("/accounts")
	if reply["status"] != 200:
		return false
	var games: Array = reply["body"]["games"]
	var copies: Array = games.filter(func(game: Dictionary) -> bool:
		return game["workId"] == work and not game["installed"])
	if copies.is_empty():
		return false
	for game: Dictionary in copies:
		if game["state"] in ["running", "waiting"]:
			await _offer_to_stop(game, title)
			return true
	var rows: Array[String] = []
	var asks_first: bool = false
	for game: Dictionary in copies:
		rows.append("Install from %s" % StorePart.NAMES[game["store"]])
		asks_first = asks_first or game["store"] == "steam"
	rows.append("Not now")
	var text: String = "You have it, and it is not on this computer yet."
	if asks_first:
		text += " Steam opens and asks you to confirm. The first time, you also sign in there."
	var choice: int = await _host.ask("Install %s?" % title, text, rows)
	if choice >= 0 and choice < copies.size():
		await ask(copies[choice], "install")
	return true


func _offer_to_stop(game: Dictionary, title: String) -> void:
	if await _host.ask(title, state_of(game), ["Go on", stop_name(game)]) == 1:
		await ask(game, null)


## Starts a task, or stops the one that is there with `null`.
func ask(game: Dictionary, task: Variant) -> void:
	var reply: Dictionary = await _host.client.write(
		"/accounts", {"store": game["store"], "id": game["id"], "task": task})
	if reply["status"] != 202:
		_host.say_why(reply)
		return
	if game["store"] == "steam":
		_host.noticed.emit("Opening Steam")
	elif task == "install":
		_host.noticed.emit("%s is on its way. You can go on meanwhile." % game["title"])
	follow()


## Steam alone can stop what it does.
static func stop_name(game: Dictionary) -> String:
	return "Show it in Steam" if game["store"] == "steam" else "Stop"


static func state_of(game: Dictionary) -> String:
	const DOES: Dictionary[String, String] = {
		"install": "Installing", "update": "Updating", "remove": "Deleting"}
	match game["state"]:
		"running":
			var does: String = DOES[game["task"]]
			return does if game["percent"] == null else "%s, %d%%" % [does, game["percent"]]
		"waiting":
			return "Waits for you in Steam" if game["store"] == "steam" else "Waits"
		"failed":
			return "Did not work"
	return "Installed" if game["installed"] else ""


## Shows how far everything is until nothing happens any more.
func follow() -> void:
	_again = true
	if _is_following:
		return
	_is_following = true
	while _again:
		_again = await _look()
		if _again:
			var pause: float = AGAIN_BEHIND if _host.is_away() else AGAIN
			await _host.get_tree().create_timer(pause).timeout
	_is_following = false


## Returns whether there is more to come.
func _look() -> bool:
	var reply: Dictionary = await _host.client.read("/accounts?busy=true")
	if reply["status"] != 200:
		return not _before.is_empty()
	var now: Dictionary[String, Dictionary] = {}
	var progress: Dictionary[String, String] = {}
	for game: Dictionary in reply["body"]["games"]:
		var key: String = "%s/%s" % [game["store"], game["id"]]
		if game["state"] == "failed":
			if _before.has(key):
				_host.noticed.emit("%s: %s" % [game["title"], game["reason"]])
			continue
		now[key] = game
		if game["task"] == "install" and game["workId"] != null:
			progress[game["workId"]] = state_of(game) if game["state"] == "running" else "Waiting"
	var gone: Array[String] = _before.keys().filter(func(key: String) -> bool:
		return not now.has(key) and _before[key]["task"] == "install")
	_before = now
	if progress != _host.library.progress:
		_host.library.progress.clear()
		_host.library.progress.merge(progress)
		_host.library.updated.emit()
	if not gone.is_empty():
		await _say_what_is_ready(gone)
	return not now.is_empty()


func _say_what_is_ready(keys: Array[String]) -> void:
	var reply: Dictionary = await _host.client.read("/accounts")
	if reply["status"] != 200:
		return
	for game: Dictionary in reply["body"]["games"]:
		if game["installed"] and "%s/%s" % [game["store"], game["id"]] in keys:
			_host.noticed.emit("%s is ready to play." % game["title"])
