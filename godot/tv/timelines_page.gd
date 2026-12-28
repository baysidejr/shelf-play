class_name TimelinesPage
extends SettingsPage
## The histories of games, and where new ones come from.


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = await _host.packages.rows("history")
	result.append(_host.packages.help("history", "Add a timeline from a file"))
	return result
