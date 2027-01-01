class_name GogPage
extends SettingsPage
## The games of the owner's GOG account: get them, keep them new, and delete them.

const AGAIN: float = 2.0
const DOES: Dictionary[String, String] = {
	"install": "Installing", "update": "Updating", "remove": "Deleting"}

var _waits: bool = false


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var reply: Dictionary = await _host.client.read("/gog")
	if reply["status"] != 200:
		result.append(SettingsRow.new("Your GOG games can't be read", Callable(), "Try again in a moment"))
		return result
	var view: Dictionary = reply["body"]
	var games: Array = view["games"]
	if not view["signedIn"]:
		result.append(SettingsRow.new("Sign in to GOG", _sign_in, "On GOG's own page, with the controller"))
	elif not view["isCurrent"]:
		result.append(SettingsRow.new("GOG does not answer", Callable(), "These are the games from the last time"))
	for game: Dictionary in games:
		result.append(SettingsRow.new(str(game["title"]), _open.bind(game), _hint(game), _state(game)))
	if view["signedIn"]:
		if games.is_empty():
			result.append(SettingsRow.new("This account has no games yet", Callable(), "The Store sells some"))
		result.append(SettingsRow.new("Sign out of GOG", _sign_out, "Installed games stay"))
	if not view["signedIn"] or games.any(func(game: Dictionary) -> bool:
			return game["state"] in ["running", "waiting"]):
		_look_again()
	return result


func _state(game: Dictionary) -> String:
	match game["state"]:
		"running":
			var does: String = DOES[game["task"]]
			return does if game["percent"] == null else "%s, %d%%" % [does, game["percent"]]
		"waiting":
			return "Waits"
		"failed":
			return "Did not work"
	return "Installed" if game["installed"] else ""


func _hint(game: Dictionary) -> String:
	return str(game["reason"]) if game["reason"] != null else ""


## The page changes by itself for as long as somebody looks at it.
func _look_again() -> void:
	if _waits:
		return
	_waits = true
	await _host.get_tree().create_timer(AGAIN).timeout
	_waits = false
	if _host.settings != null:
		await _host.settings.news_for_guest(self)


func _open(game: Dictionary) -> void:
	var names: Array[String] = ["Close"]
	var tasks: Array[Variant] = [null]
	var offer: Callable = func(name_of: String, task: Variant) -> void:
		names.append(name_of)
		tasks.append(task)
	if game["state"] in ["running", "waiting"]:
		if game["task"] != "remove":
			offer.call("Stop", null)
	elif game["installed"]:
		offer.call("Update or repair", "update")
		offer.call("Delete from this computer", "remove")
	else:
		offer.call("Install" if game["state"] == null else "Try again", "install")
	var text: String = _hint(game) if not _hint(game).is_empty() else _state(game)
	var choice: int = await _host.ask(str(game["title"]), text, names)
	if choice < 1:
		return
	if tasks[choice] == "remove":
		var sure: String = "You can install it again. What it saved stays on this computer."
		if await _host.ask("Delete %s?" % game["title"], sure, ["Keep it", "Delete"]) != 1:
			return
	var reply: Dictionary = await _host.client.write("/gog", {"id": game["id"], "task": tasks[choice]})
	if reply["status"] != 202:
		_host.say_why(reply)


func _sign_in() -> void:
	var reply: Dictionary = await _host.client.write("/gog/sign-in", {})
	if reply["status"] == 202:
		_host.noticed.emit("Opening GOG")
	else:
		_host.say_why(reply)


func _sign_out() -> void:
	if await _host.ask("Sign out of GOG?", "Installed games stay.", ["Stay signed in", "Sign out"]) != 1:
		return
	var reply: Dictionary = await _host.client.write("/gog/sign-in", {}, "", HTTPClient.METHOD_DELETE)
	if reply["status"] != 204:
		_host.say_why(reply)
