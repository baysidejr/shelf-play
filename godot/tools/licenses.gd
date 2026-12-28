extends SceneTree
## Writes the licenses of Godot and what it contains, which a finished build has to bring along.
## Run: godot --headless --path godot --script res://tools/licenses.gd -- <file>


func _initialize() -> void:
	var file: FileAccess = FileAccess.open(OS.get_cmdline_user_args()[0], FileAccess.WRITE)
	file.store_string("Godot Engine\n\n%s\n" % Engine.get_license_text())
	for part: Dictionary in Engine.get_copyright_info():
		file.store_string("\n%s\n" % part["name"])
		for piece: Dictionary in part["parts"]:
			for owner: String in piece["copyright"]:
				file.store_string("  (c) %s\n" % owner)
			file.store_string("  License: %s\n" % piece["license"])
	var texts: Dictionary = Engine.get_license_info()
	for license: String in texts:
		file.store_string("\n%s\n\n%s\n" % [license, texts[license]])
	quit()
