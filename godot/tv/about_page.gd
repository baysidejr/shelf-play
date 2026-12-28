class_name AboutPage
extends SettingsPage
## Whose work this is, and what runs here.


func rows() -> Array[SettingsRow]:
	return [
		SettingsRow.new("About Media Center", _host.show_sheet_of.bind(AboutSheet),
			"Its license, and everybody whose work is inside"),
		SettingsRow.new("Leave Media Center", _host.offer_to_leave, "Closes this app"),
	]
