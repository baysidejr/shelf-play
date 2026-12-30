class_name ComputerPage
extends SettingsPage
## What works on this computer, and how it runs.


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var now: Dictionary = await _read("/choices")
	if now.get("opensAtSignIn") != null:
		var opens: bool = now["opensAtSignIn"]
		result.append(SettingsRow.switch("Open when this computer starts", opens, _open_at_start.bind(not opens),
			"Media Center comes up by itself, for a living-room PC"))
	var shows: bool = now.get("frontPanel", false)
	result.append(SettingsRow.switch("Front-panel display", shows, _use_front_panel.bind(not shows),
		"Shows what plays, or the time, on a small LED display in the case"))
	result.append(SettingsRow.new("What works on this computer", _explain,
		"And what to do about the rest"))
	result.append(SettingsRow.new("Try the remote and the reader", _try_devices,
		"Shows which button or tag arrives, and starts nothing"))
	result.append(SettingsRow.new("How it runs", _show_counters,
		"What the background service did since it started"))
	return result


func _open_at_start(wanted: bool) -> void:
	await _choose({"opensAtSignIn": wanted}, "Media Center opens when this computer starts."
		if wanted else "Media Center waits until you open it.")


func _use_front_panel(wanted: bool) -> void:
	await _choose({"frontPanel": wanted}, "The display in the case is on now."
		if wanted else "The display in the case is off now.")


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
