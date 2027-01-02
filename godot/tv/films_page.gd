class_name FilmsPage
extends SettingsPage
## What films and discs open in, and where their covers come from.

const PLAYERS: Dictionary[String, String] = {
	"system": "This computer's own player",
	"vlc": "VLC",
	"own": "The player from player.json",
}

const PROTECTED: Dictionary[String, Dictionary] = {
	"dvd": {
		"label": "Protected DVDs",
		"hint": "Most DVDs from a shop have copy protection",
		"text": "This gets libdvdcss, a small free library of the makers of VLC, from the packages of RPM Fusion.",
	},
	"bluray": {
		"label": "Protected Blu-rays",
		"hint": "Nearly all Blu-rays from a shop have copy protection",
		"text": "This gets MakeMKV from Flathub, several hundred megabytes. It is not open source, and by turning this on you accept its license, which is at flathub.org/apps/com.makemkv.MakeMKV. It is free for 30 days, and after that it wants a key that you buy once. Not every drive can do this, and 4K discs need a special one.",
	},
}
const LOOK_AGAIN_SECONDS: float = 2.0


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var now: Dictionary = await _read("/choices")
	if not now.is_empty():
		result.append(SettingsRow.new("Open films in", _choose_player.bind(now),
			"Every player that is installed here can be chosen", PLAYERS[now["player"]]))
	result.append_array(await _protected_rows())
	result.append_array(await ServicesPage.new(_host).rows(["tmdb"]))
	return result


func _choose_player(now: Dictionary) -> void:
	var players: Array = now["players"]
	var names: Array[String] = []
	for player: String in players:
		names.append(PLAYERS[player])
	var text: String = "VLC shows up here once it is installed. For another player, "
	text += "name its program in player.json in the library folder."
	var choice: int = await _pick("Open films in", text, names, players.find(now["player"]))
	if choice >= 0:
		await _choose({"player": players[choice]}, "Films open in: %s" % names[choice])


## Only our own system has these. It comes without what opens such discs, because not every country allows that.
func _protected_rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var now: Dictionary = await _read("/protected-discs")
	for kind: String in PROTECTED:
		if now.has(kind):
			var about: Dictionary = PROTECTED[kind]
			var state: String = now[kind]
			var row: SettingsRow = SettingsRow.switch(str(about["label"]), state == "on",
				_switch_protected.bind(kind, state), str(about["hint"]))
			if state == "getting":
				row.value = "Getting ready"
			elif state == "failed":
				row.value = "Did not work"
			result.append(row)
	if now.get("bluray") == "on":
		result.append(SettingsRow.new("Key for MakeMKV", _enter_key, "For Blu-rays after its trial of 30 days"))
	return result


## MakeMKV keeps it itself, and nobody can read it back here.
func _enter_key() -> void:
	var text: String = ("You buy a key once at makemkv.com, and it works for every version. Without one, MakeMKV opens " +
		"Blu-rays for 30 days. DVDs need no key.")
	if await _host.ask("Key for MakeMKV", text, ["Enter your key", "Not now"]) != 0:
		return
	var key: String = await _host.settings.ask_for_key("Your key for MakeMKV")
	if key.is_empty():
		return
	var reply: Dictionary = await _host.client.write("/protected-discs/key", {"key": key.strip_edges()}, "",
		HTTPClient.METHOD_PUT)
	if reply["status"] == 204:
		_host.noticed.emit("MakeMKV takes your key.")
	else:
		_host.say_why(reply)


func _switch_protected(kind: String, state: String) -> void:
	var about: Dictionary = PROTECTED[kind]
	match state:
		"getting":
			_host.noticed.emit("This page says when it is ready.")
		"on":
			if await _ask_for(kind, false):
				_host.noticed.emit("%s: off" % about["label"])
		_:
			var text: String = str(about["text"]) + " Not every country allows this, even for discs that you own."
			if await _host.ask("Turn on %s?" % about["label"], text, ["Not now", "Turn on"]) == 1 \
					and await _ask_for(kind, true):
				_host.noticed.emit("Getting it from the internet. This page says when it is ready.")
				_follow(kind)


func _ask_for(kind: String, on: bool) -> bool:
	var reply: Dictionary = await _host.client.write("/protected-discs", {"kind": kind, "on": on})
	if reply["status"] in [202, 204]:
		return true
	_host.say_why(reply)
	return false


## Shows how it ended, also to somebody who left the page.
func _follow(kind: String) -> void:
	while true:
		await _host.get_tree().create_timer(LOOK_AGAIN_SECONDS).timeout
		var now: Dictionary = await _read("/protected-discs")
		if now.is_empty():
			return
		if now[kind] != "getting":
			_host.noticed.emit(("%s play now." if now[kind] == "on"
				else "%s can't play yet. Is this computer on the internet? Then try again.") % PROTECTED[kind]["label"])
			if _host.settings != null:
				_host.settings.news_for("Film player")
			return
