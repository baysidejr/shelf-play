extends Control
## Shows an example theme with sample data. Games are never started: requests appear on screen.
## Choose another with `godot --path godot -- --theme=column --library=empty --reduced-motion`.
## `--package=<directory>` shows an installed theme instead.

const NOTICE_SECONDS: float = 3.0

@onready var _view: MediaThemeView = %ThemeView
@onready var _notice: Label = %Notice


func _ready() -> void:
	_view.requested.connect(_show_request)
	show_theme(_options())


func show_theme(options: Dictionary[String, String]) -> void:
	var directory: String = options.get("package", "")
	var file: String = "themes/%s.theme.json" % options.get("theme", "stadia")
	if not directory.is_empty():
		file = directory.path_join("theme.json")
	_view.navigator = null
	_view.art = MediaThemeView.sample_art(directory.path_join("assets"))
	var issues: Array[Dictionary] = _view.open(
		_read(file),
		_read("fixtures/projections/%s.json" % options.get("library", "mixed")),
		options.has("reduced-motion")
	)
	_view.visible = _view.navigator != null
	if _view.navigator == null:
		var recovery: RecoveryScreen = RecoveryScreen.new("%s: %s" % [file, issues[0]["code"]])
		recovery.retried.connect(func() -> void:
			recovery.queue_free()
			show_theme(options))
		recovery.closed.connect(get_tree().quit)
		add_child(recovery)
	elif not issues.is_empty():
		_show_notice("This theme has a problem: %s" % [issues[0]])


func _show_request(request: Dictionary) -> void:
	var action: String = request["action"]
	if action in ["launch_selection", "play_event"]:
		var title: String = _view.navigator.library.title_of(str(request["workId"]))
		_show_notice("Would start %s" % title)
	elif action == "explain_place":
		_show_notice("The event you last read is no longer here. This is the closest one.")
	else:
		_show_notice("Would run %s" % action)


func _show_notice(text: String) -> void:
	_notice.text = text
	_notice.show()
	await get_tree().create_timer(NOTICE_SECONDS).timeout
	if _notice.text == text:
		_notice.hide()


static func _options() -> Dictionary[String, String]:
	var options: Dictionary[String, String] = {}
	for argument: String in OS.get_cmdline_user_args():
		var parts: PackedStringArray = argument.trim_prefix("--").split("=", true, 1)
		options[parts[0]] = parts[1] if parts.size() > 1 else ""
	return options


## The samples live beside the Godot project, so this runs from a source checkout.
static func _read(path: String) -> Dictionary:
	if path.is_relative_path():
		path = ProjectSettings.globalize_path("res://").path_join("..").path_join(path)
	if not FileAccess.file_exists(path):
		return {}
	var value: Variant = JSON.parse_string(FileAccess.get_file_as_string(path))
	return value if value is Dictionary else {}
