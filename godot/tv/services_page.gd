class_name ServicesPage
extends SettingsPage
## Services on the internet that take a key of the owner's own. The service keeps the keys, and never
## shows them.

const STATES: Dictionary[String, String] = {
	"missing": "Not set",
	"kept": "Saved",
	"works": "Works",
	"refused": "Refused",
	"silent": "No answer",
}
const SERVICES: Dictionary[String, Dictionary] = {
	"tmdb": {
		"label": "The Movie Database",
		"hint": "Finds covers for films. The key is free.",
		"where": "Get a free key at themoviedb.org, in your account's settings, under API.",
	},
	"anthropic": {
		"label": "Claude",
		"hint": "Writes timelines for your games. Anthropic charges you for each one.",
		"where": "Get a key at platform.claude.com, under API keys.",
	},
	"github": {
		"label": "GitHub",
		"hint": "Only for sharing your own timelines. The key is free.",
		"where": "Get a token (classic) at github.com/settings/tokens and tick only public_repo. The owner of game-timelines can use a fine-grained one with Contents set to read and write.",
	},
	"igdb": {
		"label": "IGDB",
		"hint": "Knows most games, with ratings from critics. The key is free.",
		"where": "Turn on two-factor sign-in at twitch.tv. Then register an app of your own at dev.twitch.tv/console, with http://localhost as its address. It gets a Client ID and a Client Secret.",
		"parts": ["Client ID", "Client Secret"],
	},
	"thegamesdb": {
		"label": "TheGamesDB",
		"hint": "Made by volunteers. A key has a number of requests for each month.",
		"where": "Ask for a key at forums.thegamesdb.net.",
	},
}


func rows(names: Array = SERVICES.keys()) -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var reply: Dictionary = await _host.client.read("/keys")
	if reply["status"] != 200:
		var answer: Dictionary = reply["body"] if reply["body"] is Dictionary else {}
		result.append(SettingsRow.new("Your keys can't be read", Callable(),
			str(answer.get("message", "Try again."))))
		return result
	for key: Dictionary in reply["body"]:
		if key["name"] in names:
			var service: Dictionary = SERVICES[key["name"]]
			result.append(SettingsRow.new(str(service["label"]), _open.bind(key),
				str(service["hint"]), STATES[key["state"]]))
	return result


## For something that needs a key which is not there.
func set_up(key: String) -> void:
	await _open({"name": key, "state": "missing"})


func _open(key: Dictionary) -> void:
	var service: Dictionary = SERVICES[key["name"]]
	var path: String = "/keys/" + str(key["name"])
	if key["state"] == "missing":
		var ways: String = "%s\n\nYou can also put it in this file, and choose Settings again. Media Center takes it from there:\n%s" % [
			service["where"], _host.client.data.path_join("keys.json")]
		if await _host.ask("%s needs a key" % service["label"], ways, ["Enter your key", "Not now"]) == 0:
			await _enter(service, path)
		return
	var place: String = ("Your key is encrypted, and only this computer can open it." if key["locked"]
		else "This computer can't encrypt your key. It is in a file that other accounts can't read.")
	match await _host.ask(str(service["label"]), "%s\n\n%s" % [service["where"], place],
		["Check the key", "Enter another key", "Take the key away"]):
		0:
			_say(service, await _host.client.write(path + "/check", {}))
		1:
			await _enter(service, path)
		2:
			await _keep(service, path, "")


func _enter(service: Dictionary, path: String) -> void:
	var parts: Array[String] = []
	for part: String in service.get("parts", ["key"]):
		var text: String = await _host.settings.ask_for_key("Your %s for %s" % [part, service["label"]])
		if text.is_empty():
			return
		parts.append(text.strip_edges())
	await _keep(service, path, ":".join(parts))


func _keep(service: Dictionary, path: String, text: String) -> void:
	_say(service, await _host.client.write(path, {"key": text}, "", HTTPClient.METHOD_PUT))


func _say(service: Dictionary, reply: Dictionary) -> void:
	if reply["status"] != 200:
		_host.say_why(reply)
		return
	var label: String = service["label"]
	match reply["body"]["state"]:
		"missing":
			_host.noticed.emit("There is no key for %s now." % label)
		"works":
			_host.noticed.emit("%s takes your key." % label)
		"refused":
			_host.noticed.emit("%s refuses this key. Look for a missing letter." % label)
		_:
			_host.noticed.emit("The key is saved. %s does not answer now." % label)
