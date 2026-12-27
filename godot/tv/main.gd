extends Control
## Shows an example theme with sample data. Games are never started: requests appear on screen.
## Choose another with `godot --path godot -- --theme=column --library=empty --reduced-motion`.

const NOTICE_SECONDS: float = 3.0

@onready var _view: MediaThemeView = %ThemeView
@onready var _notice: Label = %Notice


func _ready() -> void:
	var options: Dictionary[String, String] = _options()
	var theme_id: String = options.get("theme", "stadia")
	var library_id: String = options.get("library", "mixed")
	var issues: Array[Dictionary] = _view.open(
		_read("themes/%s.theme.json" % theme_id),
		_read("fixtures/projections/%s.json" % library_id),
		options.has("reduced-motion")
	)
	_view.requested.connect(_show_request)
	if not issues.is_empty():
		_show_notice("This theme cannot be shown: %s" % [issues[0]])


func _show_request(request: Dictionary) -> void:
	var action: String = request["action"]
	if action in ["launch_selection", "play_event"]:
		var title: String = _view.navigator.library.title_of(str(request["workId"]))
		_show_notice("Would start %s" % title)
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
	var root: String = ProjectSettings.globalize_path("res://").path_join("..")
	var value: Variant = JSON.parse_string(FileAccess.get_file_as_string(root.path_join(path)))
	return value if value is Dictionary else {}
