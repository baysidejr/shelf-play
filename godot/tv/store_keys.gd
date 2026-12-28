class_name StoreKeys
extends StorePart
## A keyboard for a text, such as the name of a game. A real keyboard works too.

signal entered(text: String)

const KEY: Vector2 = Vector2(112.0, 84.0)
const GAP: float = 12.0
const LINE: float = 96.0
## The end of a long text is what somebody types.
const FITTING: int = 44

var rows: Array[String] = ["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm:-&"]
## The keys below those. The last one is done with the text.
var last: Array[String] = ["Space", "Delete", "Clear", "Search"]
var placeholder: String = "Name of a game"
var most: int = 60
var text: String = ""
var row: int = 1
var column: int = 0


func press(input: String) -> bool:
	match input:
		"left", "right":
			column = clampi(column + (1 if input == "right" else -1), 0, _count(row) - 1)
		"up", "down":
			if input == "up" and row == 0:
				return false
			var next: int = clampi(row + (1 if input == "down" else -1), 0, rows.size())
			# The keys of the last row are wider.
			column = floori((column + 0.5) * _count(next) / _count(row))
			row = next
		"play":
			text = text.left(-1)
		"ok":
			_use()
		_:
			return false
	refresh()
	return true


## A key of a real keyboard. Says whether it was for the text.
func type(event: InputEventKey) -> bool:
	if not event.pressed or event.ctrl_pressed or event.alt_pressed or event.meta_pressed:
		return false
	if event.keycode == KEY_BACKSPACE and not text.is_empty():
		text = text.left(-1)
	elif event.keycode in [KEY_ENTER, KEY_KP_ENTER] and event.unicode == 0 and not text.is_empty():
		return false
	elif event.unicode >= 32 and event.unicode != 127:
		text = (text + String.chr(event.unicode)).left(most)
	else:
		return false
	refresh()
	return true


func spoken_name() -> String:
	var key: String = last[column] if row == rows.size() else rows[row][column]
	return "%s. %s" % [key, text] if not text.is_empty() else key


func _use() -> void:
	if row < rows.size():
		text = (text + rows[row][column]).left(most)
		return
	_use_last(last[column])


func _use_last(key: String) -> void:
	match key:
		"Space":
			text = (text + " ").left(most)
		"Delete":
			text = text.left(-1)
		"Clear":
			text = ""
		"Search":
			if not text.strip_edges().is_empty():
				entered.emit(text.strip_edges())


func _count(of_row: int) -> int:
	return last.size() if of_row == rows.size() else rows[of_row].length()


func _draw() -> void:
	var width: float = 10.0 * KEY.x + 9.0 * GAP
	var left: float = (size.x - width) / 2.0
	var field: Rect2 = Rect2(left, 0.0, width, LINE)
	style.surface(self, field, style.card, style.corner)
	var shown: String = text.right(FITTING) if not text.is_empty() else placeholder
	style.text(self, field.grow_individual(-28.0, 0.0, -28.0, 0.0), shown + ("|" if text else ""),
		font_size(40), style.bold, style.TEXT if text else style.MUTED_TEXT,
		HORIZONTAL_ALIGNMENT_LEFT, true)
	for line: int in rows.size() + 1:
		var count: int = _count(line)
		var key: Vector2 = Vector2((width - (count - 1) * GAP) / count, KEY.y)
		for index: int in count:
			var rect: Rect2 = Rect2(Vector2(left + index * (key.x + GAP),
				LINE + 32.0 + line * (key.y + GAP)), key)
			var is_last: bool = line == rows.size()
			var is_done: bool = is_last and index == last.size() - 1
			style.surface(self, rect,
				MediaThemeStyle.readable(style.accent) if is_done else style.card, style.corner)
			style.text(self, rect, last[index] if is_last else rows[line][index], font_size(34),
				style.bold, style.TEXT, HORIZONTAL_ALIGNMENT_CENTER, true)
			if has_focus() and line == row and index == column:
				style.ring(self, rect, style.corner)
