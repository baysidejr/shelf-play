class_name LookPage
extends SettingsPage
## The theme, how often it changes, and how everything is shown.

const MODES: Dictionary[String, String] = {
	"fixed": "Never", "startup": "At every start", "daily": "Every day", "weekly": "Every week"}


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var looks: Dictionary = await _read("/appearance")
	if not looks.is_empty():
		var installed: Array = looks["installed"]
		var now: Dictionary = looks["appearance"] if looks["appearance"] != null else {}
		if not installed.is_empty():
			result.append(SettingsRow.new("Theme", _choose_theme.bind(installed),
				"What Media Center looks like", _host.theme_title()))
		if installed.size() > 1:
			var mode: String = now.get("mode", "fixed")
			result.append(SettingsRow.new("Change the theme by itself", _choose_mode.bind(installed, mode),
				"Takes turns between all themes", MODES[mode]))
	result.append(SettingsRow.switch("Larger text", _host.text_scale > 1.0, func() -> void:
		await _show_as({"largeText": _host.text_scale <= 1.0}), "Easier to read from far away"))
	result.append(SettingsRow.switch("Less motion", _host.reduced_motion, func() -> void:
		await _show_as({"reducedMotion": not _host.reduced_motion}),
		"Everything moves at once instead of gliding"))
	result.append_array(await _host.packages.rows("theme"))
	result.append(_host.packages.help("theme", "Add a theme from a file"))
	return result


func _show_as(wanted: Dictionary) -> void:
	if await _choose(wanted):
		await _host.read_display()
		await _host.show_theme()


func _choose_theme(installed: Array) -> void:
	var names: Array[String] = []
	for theme: String in installed:
		names.append(theme.capitalize())
	var choice: int = await _pick("Which theme?", "", names, installed.find(_host.theme_id))
	if choice >= 0:
		await _change({"mode": "fixed", "themeId": installed[choice], "pool": installed})


func _choose_mode(installed: Array, now: String) -> void:
	var modes: Array[String] = MODES.keys()
	var names: Array[String] = []
	names.assign(MODES.values())
	var choice: int = await _pick("When should the theme change?", "", names, modes.find(now))
	if choice < 0:
		return
	var wanted: Dictionary = {"mode": modes[choice], "pool": installed}
	if modes[choice] == "fixed":
		wanted["themeId"] = _host.theme_id if installed.has(_host.theme_id) else installed[0]
	await _change(wanted)


func _change(wanted: Dictionary) -> void:
	wanted["avoidRepeat"] = true
	var reply: Dictionary = await _host.client.write("/appearance", wanted, "", HTTPClient.METHOD_PUT)
	if reply["status"] == 204:
		await _host.show_theme()
	else:
		_host.noticed.emit("That theme can't be used any more.")
