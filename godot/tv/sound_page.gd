class_name SoundPage
extends SettingsPage
## Where the sound comes from, and how loud it is.

const STEPS: Array[int] = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100]


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var view: Dictionary = await _read("/sound")
	var outputs: Array = view.get("outputs", [])
	if outputs.is_empty():
		result.append(SettingsRow.new("No place for sound was found", Callable(),
			"Turn on the TV or the amplifier, and look again"))
		return result
	for output: Dictionary in outputs:
		if output["inUse"]:
			var volume: int = output["volume"]
			result.append(SettingsRow.new("Volume", _ask_how_loud.bind(volume), "", "%d%%" % volume))
	for output: Dictionary in outputs:
		result.append(SettingsRow.new(str(output["name"]), _use.bind(output), "",
			"In use" if output["inUse"] else ""))
	return result


func _ask_how_loud(now: int) -> void:
	var names: Array[String] = []
	for step: int in STEPS:
		names.append("%d%%" % step)
	var choice: int = await _pick("Volume", "", names, clampi(roundi(now / 10.0) - 1, 0, STEPS.size() - 1))
	if choice >= 0:
		await _change({"volume": STEPS[choice]}, "")


func _use(output: Dictionary) -> void:
	await _change({"output": output["id"]}, "The sound comes from " + str(output["name"]))


func _change(wanted: Dictionary, done: String) -> void:
	var reply: Dictionary = await _host.client.write("/sound", wanted)
	if reply["status"] != 204:
		_host.say_why(reply)
	elif not done.is_empty():
		_host.noticed.emit(done)
