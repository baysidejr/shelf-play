extends SceneTree
## Reports how long the drawn theme takes to show each of 1,000 presses.
## Run on the media PC: godot --path godot --script res://tests/measure_focus.gd
##
## This covers input handling to the end of the frame. It leaves out the remote and the display,
## which need a high-speed camera.

const PRESSES: int = 1000
const ROUTE: Array[String] = ["down", "right", "right", "left", "up", "right", "down", "left"]


func _initialize() -> void:
	await process_frame
	var view: MediaThemeView = MediaThemeView.new()
	root.add_child(view)
	view.open(_read("themes/stadia.theme.json"), _read("fixtures/projections/mixed.json"))
	for press: int in PRESSES:
		view.press(ROUTE[press % ROUTE.size()])
		await process_frame
		await process_frame
	var sorted: Array[int] = view.timings.duplicate()
	sorted.sort()
	print("%s, %s, %s" % [
		OS.get_name(), RenderingServer.get_video_adapter_name(), root.size
	])
	for percentile: int in [50, 95, 99]:
		@warning_ignore("integer_division")
		var index: int = mini(sorted.size() * percentile / 100, sorted.size() - 1)
		print("p%d: %.1f ms" % [percentile, sorted[index] / 1000.0])
	quit()


func _read(path: String) -> Dictionary:
	var source: String = ProjectSettings.globalize_path("res://").path_join("..").path_join(path)
	return JSON.parse_string(FileAccess.get_file_as_string(source))
