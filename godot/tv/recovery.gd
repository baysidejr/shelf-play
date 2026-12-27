class_name RecoveryScreen
extends Control
## Shown when no theme can start. It uses nothing from any theme, so a broken one can't break it.

signal retried
signal closed

const MARGIN: float = 160.0


func _init(reason: String) -> void:
	set_anchors_preset(Control.PRESET_FULL_RECT)
	var back: ColorRect = ColorRect.new()
	back.color = Color("#121212")
	back.set_anchors_preset(Control.PRESET_FULL_RECT)
	add_child(back)
	var rows: VBoxContainer = VBoxContainer.new()
	rows.set_anchors_and_offsets_preset(
		Control.PRESET_FULL_RECT, Control.PRESET_MODE_MINSIZE, int(MARGIN))
	rows.alignment = BoxContainer.ALIGNMENT_CENTER
	rows.add_theme_constant_override("separation", 32)
	add_child(rows)
	rows.add_child(_text("No theme can start", 64))
	rows.add_child(_text("Your games, films and tags are safe. Try again, or install another theme "
		+ "from Theme Studio.", 32))
	rows.add_child(_text(reason, 24))
	rows.add_child(_button("Try again", retried))
	rows.add_child(_button("Close", closed))


func _ready() -> void:
	var first: Button = find_children("*", "Button", true, false)[0]
	first.grab_focus()


static func _text(text: String, height: int) -> Label:
	var label: Label = Label.new()
	label.text = text
	label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	label.add_theme_font_size_override("font_size", height)
	return label


static func _button(text: String, pressed_signal: Signal) -> Button:
	var button: Button = Button.new()
	button.text = text
	button.size_flags_horizontal = Control.SIZE_SHRINK_BEGIN
	button.custom_minimum_size = Vector2(320.0, 80.0)
	button.add_theme_font_size_override("font_size", 32)
	button.pressed.connect(func() -> void: pressed_signal.emit())
	return button
