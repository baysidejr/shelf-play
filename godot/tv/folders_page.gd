class_name FoldersPage
extends SettingsPage
## Where the games and films are. Media Center only reads these folders.

const CONTENTS: Dictionary[String, String] = {
	"steam": "Steam games", "gog": "GOG games", "movies": "Films", "manual": "One game"}
const USE_THIS: String = "Use this folder"
const UP: String = "Go up"


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var reply: Dictionary = await _host.client.read("/folders")
	if reply["status"] == 200:
		for folder: Dictionary in reply["body"]["folders"]:
			var state: String = CONTENTS[folder["contents"]]
			if not folder["isThere"]:
				state = "Not connected"
			result.append(SettingsRow.new(
				str(folder["name"]), _look_at.bind(folder), str(folder["path"]), state))
		for folder: Dictionary in reply["body"]["suggested"]:
			result.append(SettingsRow.new("Add your %s" % CONTENTS[folder["contents"]],
				_add.bind(str(folder["path"]), str(folder["contents"])), str(folder["path"]), "Found"))
	elif reply["body"] is Dictionary:
		var answer: Dictionary = reply["body"]
		result.append(SettingsRow.new("The list of folders can't be read", Callable(),
			str(answer.get("message", ""))))
	if await _can("install.gog"):
		result.append(SettingsRow.new("Your GOG games", _show_gog_games, "Install the games of your account"))
	result.append(SettingsRow.new("Open Steam", _open_steam,
		"Sign in and install games there. They show up here by themselves"))
	result.append(SettingsRow.new("Add a folder", _browse, "With Steam games, GOG games or films"))
	result.append(SettingsRow.new("Look for new games and films", _look_now,
		"This also happens by itself every ten minutes"))
	result.append(SettingsRow.new("Show hidden titles", _choose_hidden, "And put one back"))
	return result


func _show_gog_games() -> void:
	_host.settings.show_guest(GogPage.new(_host), "Your GOG games")


func _open_steam() -> void:
	var reply: Dictionary = await _host.client.write("/steam", {})
	if reply["status"] == 202:
		_host.noticed.emit("Opening Steam")
	else:
		_host.say_why(reply)


func _look_at(folder: Dictionary) -> void:
	var text: String = "%s\n\n%s" % [CONTENTS[folder["contents"]], folder["path"]]
	var choice: int = await _host.ask(str(folder["name"]), text, ["Keep it", "Take it off the list"])
	if choice != 1:
		return
	var reply: Dictionary = await _host.client.write(
		"/folders/" + str(folder["name"]).uri_encode(), {}, "", HTTPClient.METHOD_DELETE)
	if reply["status"] == 204:
		_host.noticed.emit("%s is off the list. Its files are still there." % folder["name"])
	else:
		_host.say_why(reply)


func _look_now() -> void:
	var reply: Dictionary = await _host.client.write("/folders/look", {})
	if reply["status"] == 202:
		_host.noticed.emit("Looking for new games and films")
	else:
		_host.say_why(reply)


## Goes through the folders of this computer with the remote.
func _browse() -> void:
	var path: String = ""
	while true:
		var places: Array[String] = _drives() if path.is_empty() else _below(path)
		var names: Array[String] = []
		if not path.is_empty():
			names.append(USE_THIS)
			names.append(UP)
		for place: String in places:
			names.append(place if path.is_empty() else place.get_file())
		var start: int = 2 if not path.is_empty() and not places.is_empty() else 0
		var choice: int = await _pick(
			"Where are your games or films?", path, names, start)
		if choice < 0:
			return
		if path.is_empty():
			path = places[choice]
		elif names[choice] == USE_THIS and choice == 0:
			await _add(path)
			return
		elif choice == 1:
			path = "" if _drives().has(path) or path.get_base_dir() == path else path.get_base_dir()
		else:
			path = places[choice - 2]


func _add(path: String, contents: String = "") -> void:
	var body: Dictionary = {"path": path}
	if not contents.is_empty():
		body["contents"] = contents
	var reply: Dictionary = await _host.client.write("/folders", body)
	var answer: Dictionary = reply["body"] if reply["body"] is Dictionary else {}
	if answer.get("code", "") == "NOTHING_FOUND":
		var text: String = "There are no games or films in it yet. Films that you put there later show up."
		if await _host.ask("Use this folder for films?", text, ["Don't add it", "Use it for films"]) == 1:
			await _add(path, "movies")
	elif reply["status"] == 200:
		_host.noticed.emit("%s is added: %s" % [answer["name"], CONTENTS[answer["contents"]]])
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


## The drives, or the places where people keep their files.
static func _drives() -> Array[String]:
	var found: Array[String] = []
	if OS.get_name() == "Windows":
		for index: int in DirAccess.get_drive_count():
			found.append(DirAccess.get_drive_name(index).trim_suffix("/") + "/")
		return found
	for place: String in [OS.get_environment("HOME"), "/media", "/mnt", "/Volumes", "/"]:
		if not place.is_empty() and DirAccess.dir_exists_absolute(place):
			found.append(place)
	return found


static func _below(path: String) -> Array[String]:
	var found: Array[String] = []
	var folder: DirAccess = DirAccess.open(path)
	if folder == null:
		return found
	folder.include_hidden = false
	for name: String in folder.get_directories():
		if not name.begins_with(".") and not name.begins_with("$"):
			found.append(path.path_join(name))
	return found
