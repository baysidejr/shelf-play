extends PanelContainer
## Runs Theme Studio in its own window: `godot --path godot res://addons/theme_studio/studio.tscn`.
## `-- --workspace=<directory>` opens another workspace, and `--scale=2` makes everything larger.

const ICON: Texture2D = preload("res://addons/theme_studio/icon.svg")

var _studio: Studio = Studio.new()


func _ready() -> void:
	var window: Window = get_window()
	window.title = "Theme Studio"
	# In the taskbar and the Dock. The project's own icon is the one of Media Center.
	DisplayServer.set_icon(ICON.get_image())
	window.content_scale_mode = Window.CONTENT_SCALE_MODE_DISABLED
	window.mode = Window.MODE_MAXIMIZED
	window.content_scale_factor = _scale()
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


## Text keeps its size on screens with many pixels. The editor's own rules, as Windows does not
## say how it is set up on every computer.
func _scale() -> float:
	for argument: String in OS.get_cmdline_user_args():
		if argument.begins_with("--scale="):
			return clampf(argument.trim_prefix("--scale=").to_float(), 1.0, 4.0)
	var screen: int = get_window().current_screen
	var size: Vector2i = DisplayServer.screen_get_size(screen)
	var scale_factor: float = DisplayServer.screen_get_scale(screen)
	if OS.get_name() == "Windows":
		scale_factor = maxf(scale_factor, DisplayServer.screen_get_dpi(screen) / 96.0)
	if mini(size.x, size.y) >= 1700:
		scale_factor = maxf(scale_factor, 1.5)
	return clampf(scale_factor, 1.0, 4.0)


func _notification(what: int) -> void:
	if what == NOTIFICATION_WM_CLOSE_REQUEST:
		# Leaving a field keeps what was typed there.
		get_viewport().gui_release_focus()
		await _studio.client.close()
		get_tree().quit()
