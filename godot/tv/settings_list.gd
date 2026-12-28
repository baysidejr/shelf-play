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

var rows: Array[SettingsRow] = []
var place: int = 0
## What stands here without rows.
var message: String = ""

var _scroll: float = 0.0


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
			style.MUTED_TEXT)
	for index: int in rows.size():
		var rect: Rect2 = Rect2(0.0, index * STEP - _scroll, size.x, ROW)
		if rect.position.y > -1.0 and rect.end.y < size.y + 1.0:
			_draw_row(rows[index], rect, index == place and has_focus())
	_draw_more()


func _draw_row(row: SettingsRow, rect: Rect2, is_current: bool) -> void:
	style.surface(self, rect, MediaThemeStyle.raised(style.card) if is_current else style.card,
		style.corner)
	var inner: Rect2 = rect.grow_individual(-PADDING, 0.0, -PADDING, 0.0)
	var text: Rect2 = inner
	if row.is_switch:
		text.size.x -= SWITCH.x + PADDING
		_draw_switch(row.is_on, Vector2(inner.end.x - SWITCH.x, rect.get_center().y - SWITCH.y / 2.0))
	elif not row.value.is_empty():
		text.size.x -= VALUE + PADDING
		# One line only.
		style.text(self, Rect2(inner.end.x - VALUE, rect.get_center().y - 24.0, VALUE, 48.0), row.value,
			font_size(26), style.regular, style.MUTED_TEXT, HORIZONTAL_ALIGNMENT_RIGHT, true)
	if row.hint.is_empty():
		style.text(self, text, row.label, font_size(30), style.bold, style.TEXT,
			HORIZONTAL_ALIGNMENT_LEFT, true)
	else:
		style.text(self, Rect2(text.position + Vector2(0.0, 10.0), Vector2(text.size.x, 44.0)),
			row.label, font_size(30), style.bold)
		style.text(self, Rect2(text.position + Vector2(0.0, 56.0), Vector2(text.size.x, 34.0)),
			row.hint, font_size(21), style.regular, style.MUTED_TEXT)
	if is_current:
		style.ring(self, rect, style.corner)


func _draw_switch(is_on: bool, at: Vector2) -> void:
	var rect: Rect2 = Rect2(at, SWITCH)
	style.surface(self, rect, MediaThemeStyle.readable(style.accent) if is_on else style.background,
		int(SWITCH.y / 2.0))
	var x: float = rect.end.x - SWITCH.y / 2.0 if is_on else at.x + SWITCH.y / 2.0
	draw_circle(Vector2(x, rect.get_center().y), SWITCH.y / 2.0 - 5.0,
		Color.WHITE if is_on else style.MUTED_TEXT, true, -1.0, true)


## A bar at the side says that there is more.
func _draw_more() -> void:
	var length: float = rows.size() * STEP - GAP
	if length <= size.y:
		return
	var bar: Rect2 = Rect2(size.x + 20.0, _scroll / length * size.y, 6.0, size.y / length * size.y)
	style.surface(self, bar, style.MUTED_TEXT, 3)
