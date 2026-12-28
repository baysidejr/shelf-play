class_name SettingsPage
extends RefCounted
## One page of Settings. It reads its rows from the service each time.

var _host: LiveHost


func _init(host: LiveHost) -> void:
	_host = host


func rows() -> Array[SettingsRow]:
	return []


## The body of an answer, or an empty dictionary.
func _read(path: String) -> Dictionary:
	var reply: Dictionary = await _host.client.read(path)
	return reply["body"] if reply["status"] == 200 and reply["body"] is Dictionary else {}


## Changes something, and says so or why not.
func _choose(wanted: Dictionary, done: String = "") -> bool:
	var reply: Dictionary = await _host.client.write("/choices", wanted, "", HTTPClient.METHOD_PUT)
	if reply["status"] != 204:
		_host.say_why(reply)
	elif not done.is_empty():
		_host.noticed.emit(done)
	return reply["status"] == 204


## Asks with the current answer in focus. Returns -1 after Back.
func _pick(title: String, text: String, names: Array[String], now: int) -> int:
	return await _host.ask(title, text, names, func(sheet: Sheet) -> void: sheet.start_at(now))
