class_name LookPage
extends SettingsPage
## The theme, how often it changes, and how everything is shown.

const MODES: Dictionary[String, String] = {
	"fixed": "Never", "startup": "At every start", "daily": "Every day", "weekly": "Every week"}

const VOLUMES: Dictionary[String, String] = {"off": "Off", "quiet": "Quiet", "normal": "Normal"}


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var looks: Dictionary = await _read("/appearance")
	if not looks.is_empty():
		var themes: Array = looks["themes"]
		var ids: Array = themes.map(func(theme: Dictionary) -> String: return theme["id"])
		var now: Dictionary = looks["appearance"] if looks["appearance"] != null else {}
		result.append(SettingsRow.new("Theme", _choose_theme.bind(themes, ids),
			"What Media Center looks like. It changes right away", _host.theme_title()))
		result.append(SettingsRow.new("Theme editor", _host.open_editor,
			"Make a theme of your own. You need a keyboard and a mouse"))
		var mode: String = now.get("mode", "fixed")
		result.append(SettingsRow.new("Change the theme by itself", _choose_mode.bind(ids, mode),
			"Takes turns between all themes", MODES[mode]))
	result.append(SettingsRow.switch("Larger text", _host.text_scale > 1.0, func() -> void:
		await _show_as({"largeText": _host.text_scale <= 1.0}), "Easier to read from far away"))
	result.append(SettingsRow.switch("Less motion", _host.reduced_motion, func() -> void:
		await _show_as({"reducedMotion": not _host.reduced_motion}),
		"Everything moves at once instead of gliding"))
	result.append(SettingsRow.new("Sounds", _choose_volume, "What a theme plays when you press a key",
		VOLUMES[_host.sounds.volume]))
	result.append_array(await _host.packages.rows("theme"))
	result.append(_host.packages.help("theme", "Add a theme from a file"))
	return result


func _show_as(wanted: Dictionary) -> void:
	if await _choose(wanted):
		await _host.read_display()
		await _host.show_theme()


func _choose_volume() -> void:
	var names: Array[String] = []
	names.assign(VOLUMES.values())
	var choice: int = await _pick("How loud?", "", names, VOLUMES.keys().find(_host.sounds.volume))
	if choice >= 0 and await _choose({"sounds": VOLUMES.keys()[choice]}):
		await _host.read_display()
		_host.sounds.play(ThemeSounds.OK)


func _choose_theme(themes: Array, ids: Array) -> void:
	var names: Array[String] = []
	names.assign(themes.map(func(theme: Dictionary) -> String: return theme["title"]))
	var choice: int = await _pick("Which theme?", "", names, ids.find(_host.theme_id))
	if choice >= 0:
		await _change({"mode": "fixed", "themeId": ids[choice], "pool": ids})


func _choose_mode(ids: Array, now: String) -> void:
	var modes: Array[String] = MODES.keys()
	var names: Array[String] = []
	names.assign(MODES.values())
	var choice: int = await _pick("When should the theme change?", "", names, modes.find(now))
	if choice < 0:
		return
	var wanted: Dictionary = {"mode": modes[choice], "pool": ids}
	if modes[choice] == "fixed":
		wanted["themeId"] = _host.theme_id
	await _change(wanted)


func _change(wanted: Dictionary) -> void:
	wanted["avoidRepeat"] = true
	var reply: Dictionary = await _host.client.write("/appearance", wanted, "", HTTPClient.METHOD_PUT)
	if reply["status"] == 204:
		await _host.show_theme()
	else:
		_host.noticed.emit("That theme can't be used any more.")
