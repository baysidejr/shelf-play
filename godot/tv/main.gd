extends Control
## `tools/tv.sh` runs this with `--data=<directory>`, which shows the library of the service there.
##
## A finished build shows this user's library, and Theme Studio with `--studio`.
## `studio-core` draws its previews with `--preview`.
##
## Without either, or with `--sample`, this shows an example theme with sample data. Games are never
## started then: requests appear on screen.
## Choose another with `godot --path godot -- --theme=column --library=empty --reduced-motion`.
## `--package=<directory>` shows an installed theme instead.

const STUDIO: String = "res://addons/theme_studio/studio.tscn"
const NOTICE_SECONDS: float = 3.0

@onready var _view: MediaThemeView = %ThemeView
@onready var _notice: Label = %Notice


## Set while the real library is shown.
var live: LiveHost


func _ready() -> void:
	var options: Dictionary[String, String] = _options()
	if options.has("preview"):
		hide()
		# Holds on to it while it waits for frames.
		var worker: PreviewWorker = PreviewWorker.new(get_tree())
		await worker.run(OS.get_cmdline_user_args().slice(1))
	elif options.has("studio"):
		get_tree().change_scene_to_file.call_deferred(STUDIO)
	elif MediaFiles.is_packaged() and not options.has("sample") and not options.has("data"):
		_show_library(OS.get_user_data_dir().path_join("library"), options)
	elif options.has("data"):
		_show_library(options["data"], options)
	else:
		_view.requested.connect(_show_request)
		show_theme(options)


func _show_library(data: String, options: Dictionary[String, String]) -> void:
	if MediaFiles.is_packaged() and DisplayServer.get_name() != "headless":
		get_window().mode = Window.MODE_FULLSCREEN
	live = LiveHost.new(_view)
	add_child(live)
	live.noticed.connect(_show_notice)
	live.failed.connect(func(reason: String) -> void:
		live.queue_free()
		_recover(reason, _show_library.bind(data, options)))
	if options.has("measure"):
		var minutes: float = str(options.get("minutes", "0")).to_float()
		add_child(Measurements.new(live, _view, options["measure"], minutes))
	live.open(data)


func _recover(reason: String, retry: Callable) -> void:
	var recovery: RecoveryScreen = RecoveryScreen.new(reason)
	recovery.retried.connect(func() -> void:
		recovery.queue_free()
		retry.call())
	recovery.closed.connect(get_tree().quit)
	add_child(recovery)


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
		_recover("%s: %s" % [file, issues[0]["code"]], show_theme.bind(options))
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
	if _view.look() != null:
		_notice.label_settings.font = _view.look().bold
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


## Reads a theme or sample that belongs to this app, or any other file.
static func _read(path: String) -> Dictionary:
	if path.is_relative_path():
		path = MediaFiles.root().path_join(path)
	if not FileAccess.file_exists(path):
		return {}
	var value: Variant = JSON.parse_string(FileAccess.get_file_as_string(path))
	return value if value is Dictionary else {}
