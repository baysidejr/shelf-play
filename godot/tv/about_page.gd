class_name AboutPage
extends SettingsPage
## Whose work this is, and what runs here.


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = [
		SettingsRow.new("About Media Center", _host.show_sheet_of.bind(AboutSheet),
			"Its license, and everybody whose work is inside"),
	]
	var system: Dictionary = await _read("/computer")
	if system.is_empty():
		result.append(SettingsRow.new("Leave Media Center", _host.offer_to_leave, "Closes this app"))
	else:
		var next: Variant = system["next"]
		result.push_front(SettingsRow.new("Version", _tell_about_versions.bind(next),
			"The newest one that was found" if next == null else "Version %s waits for a restart" % next,
			system["version"]))
	return result


func _tell_about_versions(next: Variant) -> void:
	_host.noticed.emit("Updates come by themselves. \"This computer\" has more about them." if next == null
		else "Restart under \"This computer\" to use version %s." % next)
