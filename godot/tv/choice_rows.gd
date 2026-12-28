class_name ChoiceRows
extends RefCounted
## What Settings offers for this computer: the player for films, and opening at sign-in.

const PLAYERS: Dictionary[String, String] = {
	"system": "this computer's own player",
	"powerDvd": "PowerDVD",
	"vlc": "VLC",
	"own": "the player from player.json",
}

var _host: LiveHost


func _init(host: LiveHost) -> void:
	_host = host


## Empty when nothing can be chosen here.
func rows() -> Dictionary[String, Callable]:
	var result: Dictionary[String, Callable] = {}
	var reply: Dictionary = await _host.client.read("/choices")
	if reply["status"] != 200:
		return result
	var now: Dictionary = reply["body"]
	for player: String in now["players"]:
		if player != now["player"]:
			result["Open films in %s" % PLAYERS[player]] = _choose.bind(
				{"player": player}, "Films open in %s from now on." % PLAYERS[player])
	if now["opensAtSignIn"] == true:
		result["Don't open Media Center when this computer starts"] = _choose.bind(
			{"opensAtSignIn": false}, "Media Center waits until you open it.")
	elif now["opensAtSignIn"] == false:
		result["Open Media Center when this computer starts"] = _choose.bind(
			{"opensAtSignIn": true}, "Media Center opens when this computer starts.")
	return result


func _choose(wanted: Dictionary, done: String) -> void:
	var reply: Dictionary = await _host.client.write("/choices", wanted, "", HTTPClient.METHOD_PUT)
	if reply["status"] == 204:
		_host.noticed.emit(done)
	else:
		_host.say_why(reply)
