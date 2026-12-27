@tool
class_name StudioInspector
extends VBoxContainer
## Edits one object from the theme document. The catalog supplies each field's type and limits.

## A field's new value, or `null` to remove it. The path leads into the object being shown.
signal changed(path: Array, value: Variant)
signal name_entered(id: String)
signal started_here
## How to arrange the selected controls: an edge for `StudioKit.aligned`, `across` or `down`.
signal arranged(how: String)
## The designer wants to add a picture and use it here.
signal picture_wanted

const LABEL_WIDTH: float = 130.0
const RECT_NAMES: Array[String] = ["X", "Y", "Width", "Height"]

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


## `focusable` holds the IDs that a focus link may point to.
func show_node(node: Dictionary, focusable: Array[String], is_initial: bool) -> void:
	var items: Array = node.get("items", [])
	if _keep([node["id"], node["kind"], node.keys(), items.size(), focusable, is_initial, assets], node):
		return
	var kind: String = node["kind"]
	var kit: Dictionary = StudioKit.KINDS[kind]
	_add_heading(str(kit["title"]))
	_editors["id"] = _line(["id"], func(text: String) -> void: name_entered.emit(text))
	_add_row("Name", _editors["id"], "Lower-case letters, digits and hyphens.")
	for index: int in 4:
		var limit: int = int(StudioKit.PAGE[index % 2])
		_editors["rect/%d" % index] = _spin(["rect", index], 0 if index < 2 else 1, limit, "px", 0)
		_add_row(RECT_NAMES[index], _editors["rect/%d" % index])
	var fields: Dictionary = MediaThemeCatalog.DATA["objects"]["node"]
	var requires: Array = MediaThemeCatalog.DATA["components"][kind]["requires"]
	var names: Array = kit["fields"].duplicate()
	for key: String in node:
		if not names.has(key) and not key in ["id", "kind", "rect", "nav"]:
			names.append(key)
	for key: String in names:
		var field: Dictionary = fields[key].duplicate()
		field["required"] = requires.has(key)
		if key == "items":
			_add_items(items.size())
		else:
			_add_field([key], field, kit.get(key, []))
	if StudioKit.can_focus(node):
		_add_focus(focusable, is_initial)
	_show_values()


## Several controls at once. They line up with `anchor`, the last one picked.
func show_group(count: int, anchor: String) -> void:
	if _keep(["group", count, anchor], {}):
		return
	_add_heading("%d controls" % count)
	var note: Label = Label.new()
	note.text = "Line up with %s:" % anchor
	add_child(note)
	_add_arrangement({"left": "Left", "center": "Center", "right": "Right"})
	_add_arrangement({"top": "Top", "middle": "Middle", "bottom": "Bottom"})
	note = Label.new()
	note.text = "Leave equal gaps:"
	add_child(note)
	_add_arrangement({"across": "Across", "down": "Down"})
	for how: String in ["across", "down"]:
		var button: Button = _editors["arrange/" + how]
		button.disabled = count < 3
		button.tooltip_text = "Needs three or more controls"
	_showing = false


func show_theme(document: Dictionary) -> void:
	if _keep(["theme"], document):
		return
	var objects: Dictionary = MediaThemeCatalog.DATA["objects"]
	_add_heading("Theme")
	_add_field(["title"], objects["theme"]["title"])
	for group: String in ["style", "motion"]:
		_add_heading(StudioKit.words(group))
		var fields: Dictionary = objects[group]
		for key: String in fields:
			if fields[key]["type"] != "const":
				_add_field([group, key], fields[key])
	_show_values()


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
				list[path[depth]][path[depth + 1]] = value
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


func _add_field(path: Array, field: Dictionary, offered: Array = []) -> void:
	var control: Control
	var required: bool = field.get("required", false)
	match field["type"]:
		"string":
			control = _line(path, func(text: String) -> void:
				_send(path, null if text.is_empty() else text))
		"integer":
			control = _number(path, field)
		"boolean":
			control = _check(path)
		"color":
			control = _color(path, required)
		"id":
			control = _choice(path, assets, true, false)
		"enum":
			var all: Array = MediaThemeCatalog.DATA["enums"][field["of"]]
			control = _choice(path, all if offered.is_empty() else offered, not required)
	var name_of: String = "/".join(path.map(str))
	_editors[name_of] = control
	_add_row("Picture" if path == ["assetId"] else StudioKit.words(str(path[-1])), control,
		str(field["doc"]))
	if path == ["assetId"]:
		add_child(_button("Add a picture…", "Copies a PNG, JPEG or WebP file into this workspace",
			func() -> void: picture_wanted.emit()))


func _add_arrangement(names: Dictionary[String, String]) -> void:
	var row: HBoxContainer = HBoxContainer.new()
	for how: String in names:
		var button: Button = _button(names[how], "", func() -> void: arranged.emit(how))
		button.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		_editors["arrange/" + how] = button
		row.add_child(button)
	add_child(row)


func _add_items(count: int) -> void:
	var destinations: Array = MediaThemeCatalog.DATA["enums"]["destination"]
	_add_heading("Items")
	for index: int in count:
		var path: Array = ["items", index, "label"]
		var label: LineEdit = _line(path, func(text: String) -> void: _send(path, text))
		var target: OptionButton = _choice(["items", index, "destination"], destinations, false)
		_editors["items/%d/label" % index] = label
		_editors["items/%d/destination" % index] = target
		var row: HBoxContainer = _add_row(str(index + 1), label)
		target.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		row.add_child(target)
		if count > 1:
			row.add_child(_button("×", "Remove this item", func() -> void:
				var next: Array = _source["items"].duplicate(true)
				next.remove_at(index)
				changed.emit(["items"], next)))
	var add: Button = _button("Add item", "", func() -> void:
		var next: Array = _source["items"].duplicate(true)
		var used: Array = next.map(func(item: Dictionary) -> String: return item["destination"])
		for destination: String in destinations:
			if not used.has(destination):
				next.append({"label": StudioKit.words(destination), "destination": destination})
				changed.emit(["items"], next)
				return)
	add.disabled = count >= destinations.size()
	_editors["items/add"] = add
	add_child(add)


func _add_focus(focusable: Array[String], is_initial: bool) -> void:
	_add_heading("Remote")
	var start: CheckBox = CheckBox.new()
	start.button_pressed = is_initial
	start.disabled = is_initial
	start.toggled.connect(func(_on: bool) -> void: started_here.emit())
	_editors["initial"] = start
	_add_row("Focus starts here", start, "The control that has focus when the screen opens.")
	var others: Array[String] = focusable.filter(
		func(id: String) -> bool: return id != _source["id"]
	)
	for direction: String in StudioKit.DIRECTIONS:
		var choice: OptionButton = _choice(["nav", direction], others, true, false)
		_editors["nav/" + direction] = choice
		_add_row(StudioKit.words(direction), choice, "Where this direction goes.")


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


func _number(path: Array, field: Dictionary) -> Control:
	var low: int = field["min"]
	if _value(path) == null and not field.has("default"):
		return _button("Automatic", "Click to choose a value", func() -> void: _send(path, low))
	var spin: SpinBox = _spin(
		path, low, int(field["max"]), str(field.get("unit", "")), int(field.get("default", low))
	)
	if field.get("required", false) or field.has("default"):
		return spin
	return _clearable(path, spin)


func _check(path: Array) -> CheckBox:
	var check: CheckBox = CheckBox.new()
	_refreshers.append(func() -> void: check.button_pressed = _value(path) == true)
	check.toggled.connect(func(on: bool) -> void: _send(path, true if on else null))
	return check


func _color(path: Array, required: bool) -> Control:
	var picker: ColorPickerButton = ColorPickerButton.new()
	picker.edit_alpha = false
	picker.custom_minimum_size.y = 32.0
	_refreshers.append(func() -> void:
		var value: Variant = _value(path)
		picker.color = Color.TRANSPARENT if value == null else Color(str(value)))
	# Saves once, when the designer has settled on a color.
	picker.popup_closed.connect(func() -> void:
		var next: String = "#" + picker.color.to_html(false).to_upper()
		if picker.color.a > 0.0 and next != str(_value(path)).to_upper():
			_send(path, next))
	return picker if required or _value(path) == null else _clearable(path, picker)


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


## Adds a button that goes back to the preset's or theme's own value.
func _clearable(path: Array, control: Control) -> HBoxContainer:
	var row: HBoxContainer = HBoxContainer.new()
	control.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	row.add_child(control)
	row.add_child(_button("×", "Back to automatic", func() -> void: _send(path, null)))
	return row


static func _button(text: String, hint: String, press: Callable) -> Button:
	var button: Button = Button.new()
	button.text = text
	button.tooltip_text = hint
	button.pressed.connect(press)
	return button
