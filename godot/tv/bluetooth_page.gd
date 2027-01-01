class_name BluetoothPage
extends SettingsPage
## Controllers, headphones and the like that need no cable.

const AGAIN: float = 3.0

var _waits: bool = false


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var view: Dictionary = await _read("/bluetooth")
	if view.is_empty():
		result.append(SettingsRow.new("Bluetooth can't be read", Callable(), "Try again in a moment"))
		return result
	if not view["hasBluetooth"]:
		result.append(SettingsRow.new("This computer has no Bluetooth", Callable(), "Plug in an adapter or use a cable"))
		return result
	var devices: Array = view["devices"]
	for device: Dictionary in devices:
		var state: String = "Connected" if device["connected"] else "Known here" if device["paired"] else ""
		result.append(SettingsRow.new(str(device["name"]), _open.bind(device), "", state))
	result.append(SettingsRow.new("Looking for more", Callable(),
		"Hold the pairing button of a controller until its light blinks fast"))
	_look_again()
	return result


## The page changes by itself for as long as somebody looks at it.
func _look_again() -> void:
	if _waits:
		return
	_waits = true
	await _host.get_tree().create_timer(AGAIN).timeout
	_waits = false
	if _host.settings != null:
		await _host.settings.news_for_guest(self)


func _open(device: Dictionary) -> void:
	var name_of: String = device["name"]
	var names: Array[String] = ["Close", "Connect"]
	if device["paired"]:
		names.append("Forget it")
	var choice: int = await _host.ask(name_of, "", names)
	if choice < 1:
		return
	var task: String = "connect" if choice == 1 else "forget"
	if choice == 1:
		_host.noticed.emit("Connecting to " + name_of)
	var reply: Dictionary = await _host.client.write("/bluetooth", {"task": task, "address": device["address"]})
	if reply["status"] != 204:
		_host.say_why(reply)
	elif choice == 1:
		_host.noticed.emit(name_of + " is connected")
