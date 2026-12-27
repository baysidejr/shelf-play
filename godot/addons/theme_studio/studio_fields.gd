@tool
class_name StudioFields
extends VBoxContainer
## Rows of editors for one part of a document. They stay in place while its shape is unchanged.

## A field's new value, or `null` to remove it. The path leads into the object being shown.
signal changed(path: Array, value: Variant)

const LABEL_WIDTH: float = 130.0

## Pictures that `assetId` may name.
var assets: Array[String] = []

var _source: Dictionary = {}
## What the current rows were built for. Rows stay in place while this is unchanged, so an edit
## never takes away the field that the designer is moving to.
var _layout: Array = []
var _editors: Dictionary[String, Control] = {}
var _refreshers: Array[Callable] = []
## Showing a value also makes its editor report a change.
var _showing: bool = false


## The editor for a field, such as `fontSize`, `style/accent`, `rect/0` or `nav/down`.
func editor(path: String) -> Control:
	return _editors.get(path)


func _keep(layout: Array, source: Dictionary) -> bool:
	_source = source
	if layout == _layout:
		_show_values()
		return true
	_layout = layout.duplicate(true)
	_showing = true
	_editors.clear()
	_refreshers.clear()
	for child: Node in get_children():
		remove_child(child)
		child.queue_free()
	return false


func _show_values() -> void:
	_showing = true
	for refresher: Callable in _refreshers:
		refresher.call()
	_showing = false


func _value(path: Array) -> Variant:
	var value: Variant = _source
	for key: Variant in path:
		if value is Dictionary:
			value = value.get(key)
		elif value is Array:
			value = value[key]
	return value


## Sends an edit. An array is replaced whole, because the document has no smaller unit there.
func _send(path: Array, value: Variant) -> void:
	if _showing or _value(path) == value:
		return
	for depth: int in path.size():
		if path[depth] is int:
			var list: Array = _value(path.slice(0, depth)).duplicate(true)
			if path.size() == depth + 1:
				list[path[depth]] = value
			else:
				var item: Dictionary = list[path[depth]]
				if value == null:
					item.erase(path[depth + 1])
				else:
					item[path[depth + 1]] = value
			changed.emit(path.slice(0, depth), list)
			return
	changed.emit(path, value)


func _add_heading(text: String) -> void:
	var label: Label = Label.new()
	label.text = text
	label.add_theme_font_size_override("font_size", 18)
	add_child(label)


func _add_row(text: String, control: Control, hint: String = "") -> HBoxContainer:
	var row: HBoxContainer = HBoxContainer.new()
	var label: Label = Label.new()
	label.text = text
	label.custom_minimum_size.x = LABEL_WIDTH
	label.tooltip_text = hint
	label.mouse_filter = Control.MOUSE_FILTER_PASS
	row.add_child(label)
	control.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	control.tooltip_text = hint
	row.add_child(control)
	add_child(row)
	return row


## Applies when the designer presses Enter or leaves the field.
func _line(path: Array, apply: Callable) -> LineEdit:
	var edit: LineEdit = LineEdit.new()
	var shown: Callable = func() -> String:
		var value: Variant = _value(path)
		return "" if value == null else str(value)
	var finish: Callable = func() -> void:
		if not _showing and edit.text != shown.call():
			apply.call(edit.text)
	edit.text_submitted.connect(func(_text: String) -> void: finish.call())
	edit.focus_exited.connect(finish)
	_refreshers.append(func() -> void:
		if edit.text != shown.call():
			edit.text = shown.call())
	return edit


func _spin(path: Array, low: int, high: int, unit: String, fallback: int) -> SpinBox:
	var spin: SpinBox = SpinBox.new()
	spin.min_value = low
	spin.max_value = high
	spin.suffix = unit
	_refreshers.append(func() -> void:
		var value: Variant = _value(path)
		spin.value = fallback if value == null else value)
	spin.value_changed.connect(func(value: float) -> void: _send(path, int(value)))
	return spin


func _check(path: Array) -> CheckBox:
	var check: CheckBox = CheckBox.new()
	_refreshers.append(func() -> void: check.button_pressed = _value(path) == true)
	check.toggled.connect(func(on: bool) -> void: _send(path, true if on else null))
	return check


func _choice(path: Array, offered: Array, optional: bool, pretty: bool = true) -> OptionButton:
	var button: OptionButton = OptionButton.new()
	button.fit_to_longest_item = false
	button.clip_text = true
	_refreshers.append(func() -> void:
		var value: Variant = _value(path)
		var values: Array = [null] if optional or value == null else []
		values.append_array(offered)
		if not values.has(value):
			values.append(value)
		button.clear()
		for index: int in values.size():
			var text: String = "None"
			if values[index] != null:
				text = StudioKit.words(str(values[index])) if pretty else str(values[index])
			button.add_item(text)
			button.set_item_metadata(index, values[index])
		button.select(values.find(value)))
	button.item_selected.connect(
		func(index: int) -> void: _send(path, button.get_item_metadata(index))
	)
	return button


## A field for several lines. It applies when the designer leaves it.
func _paragraph(path: Array, lines: int) -> TextEdit:
	var edit: TextEdit = TextEdit.new()
	edit.wrap_mode = TextEdit.LINE_WRAPPING_BOUNDARY
	edit.custom_minimum_size.y = lines * 24.0
	edit.focus_exited.connect(func() -> void: _send(path, edit.text))
	_refreshers.append(func() -> void:
		if edit.text != str(_value(path)):
			edit.text = str(_value(path)))
	return edit
