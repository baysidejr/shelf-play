class_name Sheet
extends Control
## A question or message from the TV app itself. It covers the theme and keeps the focus until it
## closes. It takes colors and type from the theme, and never its layout.

## The index of the chosen row, or -1 after Back.
signal closed(choice: int)

const WIDTH: float = 960.0
const ROW: float = 80.0
const GAP: float = 12.0
const OUTLINE: float = 4.0
## The widest outline that a theme can have.
const OUTLINE_ROOM: int = 12
const MOST_ROWS: int = 7
## More letters than this would push the rows off the screen, so they get smaller.
const LONG_TEXT: int = 600
const CORNER: int = 16

var rows: Array[String]
var chosen: int = 0

var _buttons: Array[Button] = []
var _scroll: ScrollContainer = ScrollContainer.new()
var _text: Label
var _title: Label
var _panel: PanelContainer = PanelContainer.new()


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
	center.add_child(_panel)
	_panel.add_child(column)
	_title = RecoveryScreen._text(title, 48)
	column.add_child(_title)
	if not text.is_empty():
		_text = RecoveryScreen._text(text, 28 if text.length() < LONG_TEXT else 22)
		column.add_child(_text)
	var list: VBoxContainer = VBoxContainer.new()
	list.add_theme_constant_override("separation", int(GAP))
	# Leaves room for the outline at the edges.
	var margin: MarginContainer = MarginContainer.new()
	margin.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	for side: String in ["left", "top", "right", "bottom"]:
		margin.add_theme_constant_override("margin_" + side, OUTLINE_ROOM)
	margin.add_child(list)
	for index: int in choices.size():
		var button: Button = Button.new()
		button.text = choices[index]
		button.accessibility_name = choices[index]
		button.alignment = HORIZONTAL_ALIGNMENT_LEFT
		button.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		button.custom_minimum_size.y = ROW
		button.add_theme_font_size_override("font_size", 32)
		button.pressed.connect(close.bind(index))
		_buttons.append(button)
		list.add_child(button)
	_scroll.follow_focus = true
	_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_scroll.custom_minimum_size.y = (
		minf(choices.size(), MOST_ROWS) * (ROW + GAP) - GAP + 2.0 * OUTLINE_ROOM)
	_scroll.add_child(margin)
	column.add_child(_scroll)
	_paint(Color("#1C1C1C"), Color("#333333"), Color.WHITE, int(OUTLINE), 12)


## Takes the colors and the type of the theme on the TV.
func wear(style: MediaThemeStyle) -> void:
	if style == null:
		return
	_paint(style.background.lerp(style.card, 0.35), style.card, style.focus, style.focus_width,
		style.corner)
	_title.add_theme_font_override("font", style.bold)
	_title.add_theme_color_override("font_color", style.ink)
	if _text != null:
		_text.add_theme_font_override("font", style.regular)
		_text.add_theme_color_override("font_color", style.ink)
	for button: Button in _buttons:
		button.add_theme_font_override("font", style.bold)
		for state: String in ["font_color", "font_focus_color", "font_hover_color", "font_pressed_color"]:
			button.add_theme_color_override(state, style.ink)


func _paint(back: Color, row: Color, focus: Color, width: int, corner: int) -> void:
	var background: StyleBoxFlat = _box(back, 48.0, corner + CORNER)
	background.content_margin_top = 48.0
	background.content_margin_bottom = 48.0
	background.shadow_color = MediaThemeStyle.SHADOW
	background.shadow_size = 48
	_panel.add_theme_stylebox_override("panel", background)
	var outline: StyleBoxFlat = _box(focus, 24.0, corner + width)
	outline.draw_center = false
	outline.border_color = focus
	outline.set_border_width_all(width)
	outline.set_expand_margin_all(width)
	for button: Button in _buttons:
		for state: String in ["normal", "hover", "pressed"]:
			button.add_theme_stylebox_override(state, _box(row, 24.0, corner))
		button.add_theme_stylebox_override("focus", outline)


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
			close(chosen)
		"back":
			close(-1)


func _input(event: InputEvent) -> void:
	if event is InputEventMouseButton:
		var click: InputEventMouseButton = event
		if click.pressed and click.button_index == MOUSE_BUTTON_RIGHT:
			get_viewport().set_input_as_handled()
			press("back")
		return
	if event is InputEventMouse:
		return
	get_viewport().set_input_as_handled()
	press(MediaRemoteInput.read(event))


func close(choice: int) -> void:
	queue_free()
	closed.emit(choice)


static func _box(color: Color, margin: float, corner: int) -> StyleBoxFlat:
	var box: StyleBoxFlat = StyleBoxFlat.new()
	box.bg_color = color
	box.set_corner_radius_all(corner)
	box.content_margin_left = margin
	box.content_margin_right = margin
	return box
