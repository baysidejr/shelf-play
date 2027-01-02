class_name PackageRows
extends SettingsPage
## Themes and histories that wait in the inbox.

const KINDS: Dictionary[String, String] = {
	"theme": "A theme from the inbox", "history": "The history of a game, from the inbox"}


## The ones of one kind.
func rows(kind: String = "theme") -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var waiting: Dictionary = await _host.client.read("/packages")
	if waiting["status"] != 200:
		return result
	for package: Dictionary in waiting["body"]:
		if package["kind"] == kind:
			result.append(SettingsRow.new(
				"Install %s" % package["file"], _activate.bind(package), KINDS[kind]))
	return result


## Says where the files go.
func help(kind: String, label: String) -> SettingsRow:
	var ending: String = "mctheme" if kind == "theme" else "mchistory"
	var text: String = "Put its .%s file in this folder. It shows up here at once.\n\n%s" % [
		ending, _host.client.data.path_join("inbox")]
	return SettingsRow.new(label, _host.ask.bind(label, text, ["Close"] as Array[String]),
		"Theme Studio makes these files")


## Installs a file that the editor made, which goes through the inbox like any other. Says whether it is
## on the TV now.
func install(path: String) -> bool:
	var file: String = _host.client.data.path_join("inbox").path_join(path.get_file())
	if DirAccess.copy_absolute(path, file) != OK:
		_host.noticed.emit("It could not be copied. Is there space left?")
		return false
	var done: bool = false
	var waiting: Dictionary = await _host.client.read("/packages")
	var all: Array = waiting["body"] if waiting["status"] == 200 else []
	var found: int = all.find_custom(func(package: Dictionary) -> bool:
		return package["file"] == path.get_file())
	if found < 0:
		_host.say_why(waiting)
	else:
		done = await _activate(all[found] as Dictionary)
	DirAccess.remove_absolute(file)
	return done


## Says whether it is installed now.
func _activate(package: Dictionary) -> bool:
	var body: Dictionary = {"digest": package["digest"]}
	var reply: Dictionary = await _host.client.write("/packages/activate", body)
	var answer: Dictionary = reply["body"] if reply["body"] is Dictionary else {}
	if answer.get("code", "") == "REVISION_CONFLICT":
		var text: String = "What you have read stays marked, as far as it is still there."
		if await _host.ask(
			"Replace the history that you have?", text, ["Keep mine", "Replace it"]) != 1:
			return false
		body["expectedRevision"] = int(answer["activeRevision"])
		reply = await _host.client.write("/packages/activate", body)
		answer = reply["body"] if reply["body"] is Dictionary else {}
	if reply["status"] != 200:
		var reason: String = answer.get("message", "The library service did not answer.")
		await _host.ask("%s was not installed" % package["file"], reason, ["Close"])
	elif answer.has("themeId"):
		await _host.show_theme()
	else:
		_host.noticed.emit("The history is installed.")
	return reply["status"] == 200
