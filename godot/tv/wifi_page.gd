class_name WifiPage
extends SettingsPage
## Gets the Media Center system onto the internet.

const SHORTEST: int = 8


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var view: Dictionary = await _read("/wifi")
	if view.is_empty():
		result.append(SettingsRow.new("The networks can't be read", Callable(), "Try again in a moment"))
		return result
	if view["wired"]:
		result.append(SettingsRow.new("Network cable", Callable(), "", "Connected"))
	var networks: Array = view["networks"]
	for network: Dictionary in networks:
		result.append(SettingsRow.new(str(network["name"]), _open.bind(network), _hint(network),
			"Connected" if network["connected"] else ""))
	if not view["hasWifi"]:
		result.append(SettingsRow.new("This computer has no Wi-Fi", Callable(), "" if view["wired"]
			else "Use a network cable, or plug in an adapter"))
	else:
		result.append(SettingsRow.new("Look again", func() -> void: pass))
	return result


func _hint(network: Dictionary) -> String:
	var strength: int = network["strength"]
	var parts: Array[String] = ["Strong" if strength >= 65 else "Good" if strength >= 40 else "Weak"]
	if not network["needsPassword"]:
		parts.append("open to everybody")
	if network["known"]:
		parts.append("known here")
	return ", ".join(parts)


func _open(network: Dictionary) -> void:
	var name_of: String = network["name"]
	if network["known"]:
		var offers: Array[String] = ["Close", "Connect" if not network["connected"] else "Connect again", "Forget it"]
		match await _host.ask(name_of, _hint(network), offers):
			1:
				await _connect(name_of, null)
			2:
				await _ask({"task": "forget", "name": name_of}, "This computer forgot " + name_of)
	elif network["needsPassword"]:
		var password: String = await _host.settings.ask_for_key("The password of " + name_of)
		if password.is_empty():
			return
		if password.length() < SHORTEST:
			_host.noticed.emit("A Wi-Fi password has at least %d letters or digits." % SHORTEST)
			return
		await _connect(name_of, password)
	else:
		await _connect(name_of, null)


func _connect(name_of: String, password: Variant) -> void:
	_host.noticed.emit("Connecting to " + name_of)
	await _ask({"task": "connect", "name": name_of, "password": password}, "Connected to " + name_of)


func _ask(wanted: Dictionary, done: String) -> void:
	var reply: Dictionary = await _host.client.write("/wifi", wanted)
	if reply["status"] == 204:
		_host.noticed.emit(done)
	else:
		_host.say_why(reply)
