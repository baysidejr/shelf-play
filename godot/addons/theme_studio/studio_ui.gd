@tool
class_name StudioUi
extends RefCounted
## Small controls and questions that the theme and story workspaces share.


static func title(text: String) -> Label:
	var label: Label = Label.new()
	label.text = text
	return label


static func button(text: String, hint: String, press: Callable) -> Button:
	var button: Button = Button.new()
	button.text = text
	button.tooltip_text = hint
	button.pressed.connect(press)
	return button


static func row(buttons: Array[Button]) -> HBoxContainer:
	var box: HBoxContainer = HBoxContainer.new()
	for item: Button in buttons:
		item.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		box.add_child(item)
	return box


## Asks which side to keep, and settles the project's conflict.
static func ask_about_conflict(parent: Node, project: StudioProject, paths: Array[String]) -> void:
	var dialog: ConfirmationDialog = ConfirmationDialog.new()
	dialog.title = "You both changed this"
	dialog.dialog_text = "Someone else changed the same settings:\n%s" % "\n".join(paths)
	dialog.ok_button_text = "Keep mine"
	dialog.cancel_button_text = "Use theirs"
	var answer: Callable = func(keep_mine: bool) -> void:
		dialog.queue_free()
		project.settle(keep_mine)
	dialog.confirmed.connect(answer.bind(true))
	dialog.canceled.connect(answer.bind(false))
	parent.add_child(dialog)
	dialog.popup_centered()


## Calls `apply` with an ID, or `complain` with what is wrong. With `starts` it also asks what to start
## from, and `apply` gets the index of that too.
static func ask_for_name(
	parent: Node, heading: String, start_with: String, apply: Callable, complain: Callable,
	starts: Array[String] = []
) -> void:
	var dialog: ConfirmationDialog = ConfirmationDialog.new()
	var edit_name: LineEdit = LineEdit.new()
	edit_name.text = start_with
	dialog.title = heading
	var rows: VBoxContainer = VBoxContainer.new()
	rows.add_child(edit_name)
	var start: OptionButton = OptionButton.new()
	for choice: String in starts:
		start.add_item(choice)
	if not starts.is_empty():
		rows.add_child(title("Start with"))
		rows.add_child(start)
	dialog.add_child(rows)
	dialog.register_text_enter(edit_name)
	dialog.confirmed.connect(func() -> void:
		var id: String = edit_name.text.strip_edges().to_lower().replace(" ", "-")
		dialog.queue_free()
		if StudioKit.is_id(id) and not starts.is_empty():
			apply.call(id, start.selected)
		elif StudioKit.is_id(id):
			apply.call(id)
		else:
			complain.call("Start the name with a letter, and use only letters, digits and hyphens."))
	dialog.canceled.connect(dialog.queue_free)
	parent.add_child(dialog)
	dialog.popup_centered(Vector2i(360, 100))
	edit_name.grab_focus()
	edit_name.select_all()


## Calls `apply` with the path of the chosen file.
static func ask_for_file(parent: Node, filter: String, apply: Callable) -> void:
	var dialog: FileDialog = FileDialog.new()
	dialog.access = FileDialog.ACCESS_FILESYSTEM
	dialog.file_mode = FileDialog.FILE_MODE_OPEN_FILE
	# Our own system has no other program that could ask.
	dialog.use_native_dialog = OS.get_environment("XDG_CURRENT_DESKTOP") != "media-center"
	var pictures: String = OS.get_system_dir(OS.SYSTEM_DIR_PICTURES)
	dialog.current_dir = pictures if DirAccess.dir_exists_absolute(pictures) else OS.get_environment("HOME")
	dialog.filters = [filter]
	dialog.file_selected.connect(func(path: String) -> void:
		dialog.queue_free()
		apply.call(path))
	dialog.canceled.connect(dialog.queue_free)
	parent.add_child(dialog)
	dialog.popup_centered(Vector2i(900, 600))


## Shrinks a TV page to fit in the middle of `stage`.
static func fit_page(view: Control, stage: Control) -> void:
	var zoom: float = minf(stage.size.x / StudioKit.PAGE.x, stage.size.y / StudioKit.PAGE.y)
	view.scale = Vector2(zoom, zoom)
	view.position = (stage.size - StudioKit.PAGE * zoom) / 2.0
