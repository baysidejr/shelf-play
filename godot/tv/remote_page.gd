class_name RemotePage
extends SettingsPage
## Lets the owner sign in to the Media Center system from another computer at home.


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var view: Dictionary = await _read("/remote-access")
	if view.is_empty():
		result.append(SettingsRow.new("Remote access can't be read", Callable(), "Try again in a moment"))
		return result
	var owner: Variant = view["githubName"]
	result.append(SettingsRow.switch("Let another computer in", owner != null, _stop if owner != null else _allow,
		"Over SSH, with a key and never with a password"))
	if owner != null:
		result.append(SettingsRow.new("Whose keys open it", _allow_again.bind(str(owner)),
			"Select this after the keys on GitHub changed", str(owner)))
	if view["address"] != null:
		result.append(SettingsRow.new("This computer at home", Callable(), "", str(view["address"])))
	return result


func _allow() -> void:
	var text: String = ("Whoever has an SSH key of your GitHub account can then use this computer from your home " +
		"network: see its files, run programs, update and restart it. Nobody else gets in, and it stays on " +
		"until you turn it off here.")
	if await _host.ask("Let another computer in?", text, ["Stay alone", "Choose a GitHub account"]) != 1:
		return
	var name_of: String = await _host.settings.ask_for_key("The name of your GitHub account")
	if not name_of.is_empty():
		await _allow_again(name_of)


func _allow_again(name_of: String) -> void:
	_host.noticed.emit("Getting the keys of " + name_of)
	await _ask({"task": "allow", "githubName": name_of}, "The keys of %s open this computer" % name_of)


func _stop() -> void:
	await _ask({"task": "stop"}, "Nobody gets in from another computer")


func _ask(wanted: Dictionary, done: String) -> void:
	var reply: Dictionary = await _host.client.write("/remote-access", wanted)
	if reply["status"] == 204:
		_host.noticed.emit(done)
	else:
		_host.say_why(reply)
