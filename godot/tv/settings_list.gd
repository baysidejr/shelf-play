class_name SettingsList
extends StorePart
## The rows of one Settings page.

signal chosen(row: SettingsRow)

const ROW: float = 100.0
const GAP: float = 12.0
const STEP: float = ROW + GAP
const PADDING: float = 28.0
const SWITCH: Vector2 = Vector2(76.0, 40.0)
const VALUE: float = 420.0
## Lets the page show through rows that nobody is at.
const CALM: float = 0.75

var rows: Array[SettingsRow] = []
var place: int = 0
## What stands here without rows.
var message: String = ""

var _scroll: float = 0.0


func _init(look: MediaThemeStyle, pictures: MediaArtCache, rect: Rect2) -> void:
	super(look, pictures, rect)
	mouse_filter = Control.MOUSE_FILTER_STOP


## A click does what Ok does, and the wheel what up and down do.
func _gui_input(event: InputEvent) -> void:
	var at: int = clicked(event, STEP, rows.size(), _scroll)
	if at >= 0:
		accept_event()
		grab_focus()
		place = at
		_show_place()
		press("ok")
	elif event is InputEventMouseButton:
		var wheel: InputEventMouseButton = event
		if wheel.pressed and wheel.button_index in [MOUSE_BUTTON_WHEEL_UP, MOUSE_BUTTON_WHEEL_DOWN]:
			accept_event()
			grab_focus()
			press("up" if wheel.button_index == MOUSE_BUTTON_WHEEL_UP else "down")


## Keeps the place when the same page is read again.
func fill(new: Array[SettingsRow], from_top: bool) -> void:
	rows = new
	place = 0 if from_top else clampi(place, 0, maxi(rows.size() - 1, 0))
	_show_place()


func press(input: String) -> bool:
	match input:
		"up", "down":
			place = clampi(place + (1 if input == "down" else -1), 0, maxi(rows.size() - 1, 0))
			_show_place()
		"ok":
			if place < rows.size() and rows[place].act.is_valid():
				chosen.emit(rows[place])
		_:
			return false
	return true


func spoken_name() -> String:
	return rows[place].spoken_name() if place < rows.size() else message


func _show_place() -> void:
	var most: float = maxf(0.0, rows.size() * STEP - GAP - size.y)
	_scroll = clampf(_scroll, place * STEP + ROW - size.y, place * STEP)
	_scroll = clampf(_scroll, 0.0, most)
	refresh()


func _draw() -> void:
	if rows.is_empty():
		style.text(self, Rect2(0.0, 0.0, size.x, 80.0), message, font_size(28), style.regular,
			style.muted)
	for index: int in rows.size():
		var rect: Rect2 = Rect2(0.0, index * STEP - _scroll, size.x, ROW)
		if rect.position.y > -1.0 and rect.end.y < size.y + 1.0:
			_draw_row(rows[index], rect, index == place and has_focus())
	_draw_more()


func _draw_row(row: SettingsRow, rect: Rect2, is_current: bool) -> void:
	if is_current:
		style.shadow(self, rect, style.corner, 1.0)
		style.panel(self, rect, style.raised_card, style.corner)
	else:
		style.surface(self, rect, Color(style.card, CALM), style.corner)
	var inner: Rect2 = rect.grow_individual(-PADDING, 0.0, -PADDING, 0.0)
	var text: Rect2 = inner
	if row.is_switch:
		text.size.x -= SWITCH.x + PADDING
		_draw_switch(row.is_on, Vector2(inner.end.x - SWITCH.x, rect.get_center().y - SWITCH.y / 2.0))
	elif not row.value.is_empty():
		text.size.x -= VALUE + PADDING
		# One line only.
		style.text(self, Rect2(inner.end.x - VALUE, rect.get_center().y - 24.0, VALUE, 48.0), row.value,
			font_size(26), style.regular, style.muted, HORIZONTAL_ALIGNMENT_RIGHT, true)
	if row.hint.is_empty():
		style.text(self, text, row.label, font_size(30), style.bold, style.ink,
			HORIZONTAL_ALIGNMENT_LEFT, true)
	else:
		style.text(self, Rect2(text.position + Vector2(0.0, 9.0), Vector2(text.size.x, 44.0)),
			row.label, font_size(30), style.bold)
		style.text(self, Rect2(text.position + Vector2(0.0, 53.0), Vector2(text.size.x, 34.0)),
			row.hint, font_size(23), style.regular, style.muted)
	if is_current:
		style.ring(self, rect, style.corner)


func _draw_switch(is_on: bool, at: Vector2) -> void:
	var rect: Rect2 = Rect2(at, SWITCH)
	style.surface(self, rect, style.strong if is_on else style.background,
		int(SWITCH.y / 2.0))
	var x: float = rect.end.x - SWITCH.y / 2.0 if is_on else at.x + SWITCH.y / 2.0
	draw_circle(Vector2(x, rect.get_center().y), SWITCH.y / 2.0 - 5.0,
		Color.WHITE if is_on else style.muted, true, -1.0, true)


## A bar at the side says that there is more.
func _draw_more() -> void:
	var length: float = rows.size() * STEP - GAP
	if length <= size.y:
		return
	var bar: Rect2 = Rect2(size.x + 20.0, _scroll / length * size.y, 6.0, size.y / length * size.y)
	style.surface(self, bar, style.muted, 3)
