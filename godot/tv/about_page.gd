class_name AboutPage
extends SettingsPage
## Whose work this is, and what runs here.


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = [
		SettingsRow.new("About Media Center", _host.show_sheet_of.bind(AboutSheet),
			"Its license, and everybody whose work is inside"),
	]
	if (await _read("/computer")).is_empty():
		result.append(SettingsRow.new("Leave Media Center", _host.offer_to_leave, "Closes this app"))
	return result
