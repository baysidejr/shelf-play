extends PanelContainer
## Runs Theme Studio in its own window: `godot --path godot res://addons/theme_studio/studio.tscn`.
## `-- --workspace=<directory>` opens another workspace.

var _studio: Studio = Studio.new()


func _ready() -> void:
	var window: Window = get_window()
	window.title = "Theme Studio"
	window.content_scale_mode = Window.CONTENT_SCALE_MODE_DISABLED
	window.mode = Window.MODE_MAXIMIZED
	get_tree().auto_accept_quit = false
	var margin: MarginContainer = MarginContainer.new()
	for side: String in ["left", "top", "right", "bottom"]:
		margin.add_theme_constant_override("margin_" + side, 8)
	margin.add_child(_studio)
	add_child(margin)
	var workspace: String = Studio.default_workspace()
	for argument: String in OS.get_cmdline_user_args():
		if argument.begins_with("--workspace="):
			workspace = argument.trim_prefix("--workspace=")
	_studio.start(workspace)


func _notification(what: int) -> void:
	if what == NOTIFICATION_WM_CLOSE_REQUEST:
		# Leaving a field keeps what was typed there.
		get_viewport().gui_release_focus()
		await _studio.client.close()
		get_tree().quit()
