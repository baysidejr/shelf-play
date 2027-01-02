class_name GamesPage
extends SettingsPage
## The games of the owner's accounts that are on this computer, or on their way. The others are in the library.

const AGAIN: float = 2.0

var _waits: bool = false


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var view: Dictionary = await _read("/accounts")
	if view.is_empty():
		result.append(SettingsRow.new("Your games can't be read", Callable(), "Try again in a moment"))
		return result
	for account: Dictionary in view["accounts"]:
		if account["signedIn"] and not account["isCurrent"]:
			result.append(SettingsRow.new("%s does not answer" % StorePart.NAMES[account["store"]],
				Callable(), "These are the games from the last time"))
	var here: Array = (view["games"] as Array).filter(func(game: Dictionary) -> bool:
		return game["installed"] or game["state"] != null)
	for game: Dictionary in here:
		result.append(SettingsRow.new(
			str(game["title"]), _open.bind(game), _hint(game), Installs.state_of(game)))
	if here.is_empty():
		result.append(SettingsRow.new("No game of your accounts is installed", Callable(),
			"Choose one in the library, and then Install"))
	if here.any(func(game: Dictionary) -> bool: return game["state"] in ["running", "waiting"]):
		_look_again()
	return result


func _hint(game: Dictionary) -> String:
	var store: String = StorePart.NAMES[game["store"]]
	return store if game["reason"] == null else "%s • %s" % [store, game["reason"]]


## The page changes by itself for as long as somebody looks at it.
func _look_again() -> void:
	if _waits:
		return
	_waits = true
	# Nobody else may hold on to this page any more.
	var _this: GamesPage = self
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
	var is_steam: bool = game["store"] == "steam"
	if game["state"] in ["running", "waiting"]:
		if game["task"] != "remove" or is_steam:
			offer.call(Installs.stop_name(game), null)
	elif game["installed"]:
		if not is_steam:
			offer.call("Update or repair", "update")
		offer.call("Delete from this computer", "remove")
	else:
		offer.call("Try again", "install")
	var choice: int = await _host.ask(str(game["title"]), _hint(game), names)
	if choice < 1:
		return
	# Steam asks by itself.
	if tasks[choice] == "remove" and not is_steam:
		var sure: String = "You can install it again. What it saved stays on this computer."
		if await _host.ask("Delete %s?" % game["title"], sure, ["Keep it", "Delete"]) != 1:
			return
	await _host.installs.ask(game, tasks[choice])
