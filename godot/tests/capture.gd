extends SceneTree
## Saves what a theme looks like after some input. Needs a renderer.
## Run: godot --path godot --script res://tests/capture.gd -- <theme> <library> <inputs> <png>
## Inputs are separated by commas. Use `-` for none.


func _initialize() -> void:
	var arguments: PackedStringArray = OS.get_cmdline_user_args()
	var view: MediaThemeView = MediaThemeView.new()
	root.add_child(view)
	await process_frame
	view.open(
		_read("themes/%s.theme.json" % arguments[0]),
		_read("fixtures/projections/%s.json" % arguments[1]),
		true
	)
	if arguments[2] != "-":
		for input: String in arguments[2].split(","):
			view.press(input)
	await process_frame
	await RenderingServer.frame_post_draw
	quit(root.get_texture().get_image().save_png(arguments[3]))


func _read(path: String) -> Dictionary:
	var source: String = ProjectSettings.globalize_path("res://").path_join("..").path_join(path)
	return JSON.parse_string(FileAccess.get_file_as_string(source))
