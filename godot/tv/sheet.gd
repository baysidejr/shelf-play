class_name Sheet
extends Control
## A question or message from the TV app itself. It covers the theme and keeps the focus until it
## closes, and it uses nothing from the theme.

## The index of the chosen row, or -1 after Back.
signal closed(choice: int)

const WIDTH: float = 960.0
const ROW: float = 80.0
const GAP: float = 12.0
const OUTLINE: float = 4.0
const MOST_ROWS: int = 7
## More letters than this would push the rows off the screen, so they get smaller.
const LONG_TEXT: int = 600

var rows: Array[String]
var chosen: int = 0

var _buttons: Array[Button] = []
var _scroll: ScrollContainer = ScrollContainer.new()
var _text: Label


func _init(title: String, text: String, choices: Array[String]) -> void:
	rows = choices
	set_anchors_preset(Control.PRESET_FULL_RECT)
	var shade: ColorRect = ColorRect.new()
	shade.color = Color(0.0, 0.0, 0.0, 0.7)
	shade.set_anchors_preset(Control.PRESET_FULL_RECT)
	add_child(shade)
	var center: CenterContainer = CenterContainer.new()
	center.set_anchors_preset(Control.PRESET_FULL_RECT)
	add_child(center)
	var column: VBoxContainer = VBoxContainer.new()
	column.custom_minimum_size.x = WIDTH
	column.add_theme_constant_override("separation", 24)
	var panel: PanelContainer = PanelContainer.new()
	var background: StyleBoxFlat = _box("#1C1C1C", 48.0)
	background.content_margin_top = 48.0
	background.content_margin_bottom = 48.0
	panel.add_theme_stylebox_override("panel", background)
	center.add_child(panel)
	panel.add_child(column)
	column.add_child(RecoveryScreen._text(title, 48))
	if not text.is_empty():
		_text = RecoveryScreen._text(text, 28 if text.length() < LONG_TEXT else 22)
		column.add_child(_text)
	var list: VBoxContainer = VBoxContainer.new()
	list.add_theme_constant_override("separation", int(GAP))
	# Leaves room for the outline at the edges.
	var margin: MarginContainer = MarginContainer.new()
	margin.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	for side: String in ["left", "top", "right", "bottom"]:
		margin.add_theme_constant_override("margin_" + side, int(OUTLINE))
	margin.add_child(list)
	var outline: StyleBoxFlat = _box("#FFFFFF", 24.0)
	outline.draw_center = false
	outline.border_color = Color.WHITE
	outline.set_border_width_all(int(OUTLINE))
	outline.set_expand_margin_all(OUTLINE)
	for index: int in choices.size():
		var button: Button = Button.new()
		button.text = choices[index]
		button.accessibility_name = choices[index]
		button.alignment = HORIZONTAL_ALIGNMENT_LEFT
		button.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		button.custom_minimum_size.y = ROW
		button.add_theme_font_size_override("font_size", 32)
		for state: String in ["normal", "hover", "pressed"]:
			button.add_theme_stylebox_override(state, _box("#333333", 24.0))
		button.add_theme_stylebox_override("focus", outline)
		button.pressed.connect(_close.bind(index))
		_buttons.append(button)
		list.add_child(button)
	_scroll.follow_focus = true
	_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_scroll.custom_minimum_size.y = (
		minf(choices.size(), MOST_ROWS) * (ROW + GAP) - GAP + 2.0 * OUTLINE)
	_scroll.add_child(margin)
	column.add_child(_scroll)


func _ready() -> void:
	_buttons[chosen].grab_focus()


## Marks what is chosen now, and starts there.
func start_at(index: int) -> void:
	if index >= 0 and index < rows.size():
		chosen = index
		_buttons[index].text = "%s  ✓" % rows[index]


## Replaces the text below the title. Only for a sheet that started with one.
func say(text: String) -> void:
	_text.text = text


## Applies one remote key. Nothing gets past a sheet.
func press(input: String) -> void:
	match input:
		"up", "down":
			var step: int = 1 if input == "down" else -1
			chosen = clampi(chosen + step, 0, rows.size() - 1)
			_buttons[chosen].grab_focus()
		"ok":
			_close(chosen)
		"back":
			_close(-1)


func _input(event: InputEvent) -> void:
	if event is InputEventMouse:
		return
	get_viewport().set_input_as_handled()
	press(MediaRemoteInput.read(event))


func _close(choice: int) -> void:
	queue_free()
	closed.emit(choice)


static func _box(color: String, margin: float) -> StyleBoxFlat:
	var box: StyleBoxFlat = StyleBoxFlat.new()
	box.bg_color = Color(color)
	box.set_corner_radius_all(12)
	box.content_margin_left = margin
	box.content_margin_right = margin
	return box
