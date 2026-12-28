class_name FilmsPage
extends SettingsPage
## What films and discs open in, and where their covers come from.

const PLAYERS: Dictionary[String, String] = {
	"system": "This computer's own player",
	"powerDvd": "PowerDVD",
	"vlc": "VLC",
	"own": "The player from player.json",
}


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var now: Dictionary = await _read("/choices")
	if not now.is_empty():
		result.append(SettingsRow.new("Open films in", _choose_player.bind(now),
			"Every player that is installed here can be chosen", PLAYERS[now["player"]]))
	result.append_array(await ServicesPage.new(_host).rows(["tmdb"]))
	return result


func _choose_player(now: Dictionary) -> void:
	var players: Array = now["players"]
	var names: Array[String] = []
	for player: String in players:
		names.append(PLAYERS[player])
	var text: String = "PowerDVD and VLC show up here once they are installed. For another player, "
	text += "name its program in player.json in the library folder."
	var choice: int = await _pick("Open films in", text, names, players.find(now["player"]))
	if choice >= 0:
		await _choose({"player": players[choice]}, "Films open in: %s" % names[choice])
