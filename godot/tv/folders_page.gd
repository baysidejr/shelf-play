class_name FoldersPage
extends SettingsPage
## The accounts that games come from, and the folders with films. Media Center finds both by itself.

const ASK_AGAIN: float = 2.0
## Somebody who takes longer to sign in sees it the next time this page opens.
const LONGEST_SIGN_IN: float = 15.0 * 60.0

var _waits: bool = false


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var view: Dictionary = await _read("/accounts")
	for account: Dictionary in view.get("accounts", []):
		if account["isSetUp"]:
			result.append(_row_of(account))
	if not view.is_empty():
		result.append(SettingsRow.new("Installed games", _show_games,
			"See how far a download is, update a game, or delete one"))
	result.append(SettingsRow.new("Open Steam", _open_steam, "Steam has a sign-in of its own, to install and play"))
	result.append_array(await _folders())
	result.append(SettingsRow.new("Show hidden titles", _choose_hidden, "And put one back"))
	return result


func _row_of(account: Dictionary) -> SettingsRow:
	var store: String = StorePart.NAMES[account["store"]]
	if not account["signedIn"]:
		return SettingsRow.new("Sign in to %s" % store, _sign_in.bind(account["store"]),
			"All your games show up in the library, ready to install")
	return SettingsRow.new("Your %s account" % store, _sign_out.bind(account["store"]),
		"Your games are in the library" if account["isCurrent"] else "The library shows what it said last",
		"Signed in" if account["isCurrent"] else "Does not answer")


## Games come from the accounts, so only films and games that somebody wrote into the list are here.
func _folders() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var reply: Dictionary = await _host.client.read("/folders")
	if reply["status"] != 200:
		var answer: Dictionary = reply["body"] if reply["body"] is Dictionary else {}
		result.append(SettingsRow.new("The list of folders can't be read", Callable(),
			str(answer.get("message", ""))))
		return result
	for folder: Dictionary in reply["body"]["folders"]:
		if folder["contents"] in ["movies", "manual"]:
			var kind: String = "Films" if folder["contents"] == "movies" else "One game"
			result.append(SettingsRow.new(str(folder["name"]), _look_at.bind(folder), str(folder["path"]),
				kind if folder["isThere"] else "Not connected"))
	for folder: Dictionary in reply["body"]["leftOut"]:
		if folder["isThere"]:
			result.append(SettingsRow.new("Show %s again" % folder["name"], _put_back.bind(folder),
				str(folder["path"]), "Off the list"))
	result.append(SettingsRow.new("Films on a drive", Callable(),
		"Put them in a folder called Films or Movies, and connect the drive"))
	return result


func _show_games() -> void:
	_host.settings.show_guest(GamesPage.new(_host), "Installed games")


func _open_steam() -> void:
	var reply: Dictionary = await _host.client.write("/steam", {})
	if reply["status"] == 202:
		_host.noticed.emit("Opening Steam")
	else:
		_host.say_why(reply)


func _sign_in(store: String) -> void:
	var reply: Dictionary = await _host.client.write("/accounts/" + store, {})
	if reply["status"] == 202:
		_host.noticed.emit("Opening %s" % StorePart.NAMES[store])
		_wait_for(store)
	else:
		_host.say_why(reply)


## The sign-in happens on the store's own page. This one changes when it is done.
func _wait_for(store: String) -> void:
	if _waits:
		return
	_waits = true
	# Settings can close meanwhile, and nobody else holds on to this page.
	var _this: FoldersPage = self
	var until: int = Time.get_ticks_msec() + int(LONGEST_SIGN_IN * 1000.0)
	while Time.get_ticks_msec() < until:
		await _host.get_tree().create_timer(ASK_AGAIN).timeout
		var view: Dictionary = await _read("/accounts?busy=true")
		if (view.get("accounts", []) as Array).any(func(account: Dictionary) -> bool:
				return account["store"] == store and account["signedIn"]):
			if _host.settings != null:
				await _host.settings.news_for("Games and films")
			break
	_waits = false


func _sign_out(store: String) -> void:
	var title: String = StorePart.NAMES[store]
	var text: String = "Installed games stay. The others leave the library until you sign in again. " \
		+ "This also empties the cart of %s on this TV." % title
	if await _host.ask("Sign out of %s?" % title, text, ["Stay signed in", "Sign out"]) != 1:
		return
	var reply: Dictionary = await _host.client.write(
		"/accounts/" + store, {}, "", HTTPClient.METHOD_DELETE)
	if reply["status"] == 204:
		_host.noticed.emit("You are signed out of %s." % title)
	else:
		_host.say_why(reply)


func _look_at(folder: Dictionary) -> void:
	var choice: int = await _host.ask(
		str(folder["name"]), str(folder["path"]), ["Keep it", "Take it off the list"])
	if choice != 1:
		return
	var reply: Dictionary = await _host.client.write(
		"/folders/" + str(folder["name"]).uri_encode(), {}, "", HTTPClient.METHOD_DELETE)
	if reply["status"] == 204:
		_host.noticed.emit("%s is off the list. Its files are still there." % folder["name"])
	else:
		_host.say_why(reply)


func _put_back(folder: Dictionary) -> void:
	var reply: Dictionary = await _host.client.write("/folders", {"path": folder["path"]})
	if reply["status"] == 200:
		_host.noticed.emit("%s is back." % folder["name"])
	else:
		_host.say_why(reply)


func _choose_hidden() -> void:
	var reply: Dictionary = await _host.client.read("/library?hidden=true&limit=100")
	if reply["status"] != 200:
		_host.noticed.emit("That could not be read. Try again.")
		return
	var cards: Array = reply["body"]["cards"]
	if cards.is_empty():
		_host.noticed.emit("Nothing is hidden.")
		return
	var titles: Array[String] = []
	for card: Dictionary in cards:
		titles.append(card["title"])
	var choice: int = await _host.ask("Put which title back?", "", titles)
	if choice >= 0:
		await TitlePage.new(_host).hide(cards[choice]["id"], false)
