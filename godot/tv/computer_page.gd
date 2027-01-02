class_name ComputerPage
extends SettingsPage
## What works on this computer, and how it runs.

const SOON: float = 2.0

var _is_waiting: bool = false


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = await _system_rows()
	var now: Dictionary = await _read("/choices")
	if now.get("opensAtSignIn") != null:
		var opens: bool = now["opensAtSignIn"]
		result.append(SettingsRow.switch("Open when this computer starts", opens, _open_at_start.bind(not opens),
			"Media Center comes up by itself, for a living-room PC"))
	result.append(SettingsRow.new("What works on this computer", _explain,
		"And what to do about the rest"))
	result.append(SettingsRow.new("Try the remote and the reader", _try_devices,
		"Shows which button or tag arrives, and starts nothing"))
	result.append(SettingsRow.new("How it runs", _show_counters,
		"What the background service did since it started"))
	return result


## Only where the whole system is Media Center.
func _system_rows() -> Array[SettingsRow]:
	var system: Dictionary = await _read("/computer")
	var result: Array[SettingsRow] = []
	if system.is_empty():
		return result
	result.append(SettingsRow.new("Sleep, restart or turn off", _host.offer_power))
	result.append(_guest("Internet", WifiPage.new(_host), "Wi-Fi networks, and the cable"))
	result.append(_guest("Controllers and headphones", BluetoothPage.new(_host), "Without a cable, over Bluetooth"))
	result.append(_guest("Sound", SoundPage.new(_host), "Where it comes from, and how loud"))
	if system["freeBytes"] != null:
		result.append(SettingsRow.new("Free space", _make_room, "Where your games and films are",
			"%.0f GB" % (system["freeBytes"] / 1e9)))
	if system["next"] != null:
		result.append(SettingsRow.new("Restart to update", _restart_to_update.bind(system["next"]),
			"Version %s is ready" % system["next"], system["version"]))
	elif system["isUpdating"]:
		var percent: Variant = system["updatePercent"]
		result.append(SettingsRow.new("Getting the newest version", _tell_about_updating,
			"You can go on playing meanwhile", "" if percent == null else "%d%%" % percent))
		_look_again_soon()
	else:
		result.append(SettingsRow.new("Look for an update", _update, "The last try did not work"
			if system["updateFailed"] else "This also happens by itself once a day", system["version"]))
	if system["before"] != null:
		result.append(SettingsRow.new("Go back to the version before", _go_back.bind(system["before"]),
			"If something stopped working after an update", system["before"]))
	return result


## The page follows an update while somebody looks at it.
func _look_again_soon() -> void:
	if _is_waiting:
		return
	_is_waiting = true
	await _host.get_tree().create_timer(SOON).timeout
	_is_waiting = false
	if is_instance_valid(_host.settings):
		_host.settings.news_for("This computer")


func _make_room() -> void:
	if await _can("install.gog"):
		_host.settings.show_guest(GogPage.new(_host), "Your GOG games")
	else:
		_host.noticed.emit("Delete games in the program that installed them.")


func _guest(title: String, page: SettingsPage, about: String) -> SettingsRow:
	return SettingsRow.new(title, _show.bind(page, title), about)


func _show(page: SettingsPage, title: String) -> void:
	_host.settings.show_guest(page, title)


func _restart_to_update(version: String) -> void:
	if await _host.ask("Restart now?", "It starts with version %s." % version, ["Later", "Restart"]) == 1:
		await _host.run_on_computer("restart")


func _update() -> void:
	if await _host.run_on_computer("update"):
		_host.noticed.emit("Media Center looks for an update. This page says when one is ready.")


func _tell_about_updating() -> void:
	_host.noticed.emit("This page says when it is ready.")


func _go_back(version: String) -> void:
	var text: String = ("This computer restarts with version %s. Your games and films stay. If that version " +
		"can't read your library, it uses its copy from before the update. Media Center then waits for a newer " +
		"version than the one you leave.") % version
	if await _host.ask("Go back?", text, ["Stay", "Go back"]) == 1:
		await _host.run_on_computer("goBack")


func _open_at_start(wanted: bool) -> void:
	await _choose({"opensAtSignIn": wanted}, "Media Center opens when this computer starts."
		if wanted else "Media Center waits until you open it.")


func _explain() -> void:
	var reply: Dictionary = await _host.client.read("/capabilities")
	if reply["status"] != 200:
		_host.noticed.emit("That could not be read. Try again.")
		return
	var works: Array[String] = []
	# Several things often have the same reason.
	var rest: Dictionary[String, String] = {}
	for one: Dictionary in reply["body"]["capabilities"]:
		if one["status"] == "available":
			works.append(one["label"])
		else:
			var reason: String = one["reason"]
			var label: String = one["label"]
			rest[reason] = "%s, %s" % [rest[reason], label] if rest.has(reason) else label
	var text: String = "Works: %s." % ", ".join(works)
	for reason: String in rest:
		text += "\n\n%s: %s" % [rest[reason], reason]
	await _host.ask("What works on this computer", text, ["Close"])


func _try_devices() -> void:
	var tags_view: Dictionary = await _host.client.read("/tags")
	var has_reader: bool = tags_view["status"] == 200 and tags_view["body"]["connected"]
	var reply: Dictionary = await _host.client.write("/tags/trial", {}, "", HTTPClient.METHOD_PUT)
	if reply["status"] != 204:
		_host.say_why(reply)
		return
	await _host.show_sheet(TrialSheet.new(_host.client, has_reader))
	await _host.client.write("/tags/trial", {}, "", HTTPClient.METHOD_DELETE)


func _show_counters() -> void:
	var reply: Dictionary = await _host.client.read("/diagnostics")
	if reply["status"] != 200:
		_host.noticed.emit("That could not be read. Try again.")
		return
	var counted: Dictionary = reply["body"]
	var since: String = Time.get_datetime_string_from_unix_time(
		int(counted["since"]) + int(Time.get_time_zone_from_system()["bias"]) * 60, true)
	var parts: Array[String] = [
		"Since %s, when the background service started:" % since,
		"Started: %d. Failed: %d. Unclear: %d." % [
			counted["started"], counted["failed"], counted["unclear"]],
		"Tags tapped: %d. Times the reader's program was gone: %d." % [
			counted["taps"], counted["readerLost"]],
		"Answers: %d, of which %d took longer than a tenth of a second. At most %d waited at once." % [
			counted["answers"], counted["slowAnswers"], counted["mostWaiting"]],
		"Problems: %d. Late frames since this app was opened: %d." % [
			counted["problems"], _host.late_frames],
		"The log holds no titles, tags or paths: %s" % _host.client.data.path_join("log"),
	]
	await _host.ask("How it runs", "\n\n".join(parts), ["Close"])
