@tool
extends EditorPlugin
## Shows Theme Studio as a main screen beside 2D, 3D and Script.

var _studio: Studio


func _enter_tree() -> void:
	_studio = Studio.new()
	EditorInterface.get_editor_main_screen().add_child(_studio)
	_studio.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	_studio.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_studio.hide()


func _exit_tree() -> void:
	if _studio != null:
		_studio.queue_free()


func _has_main_screen() -> bool:
	return true


func _make_visible(visible: bool) -> void:
	if _studio != null:
		_studio.visible = visible
		if visible:
			_studio.start(Studio.default_workspace())


func _get_plugin_name() -> String:
	return "Theme Studio"


func _get_plugin_icon() -> Texture2D:
	return EditorInterface.get_editor_theme().get_icon("Control", "EditorIcons")
