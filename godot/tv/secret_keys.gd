class_name SecretKeys
extends StoreKeys
## A keyboard for the key of a service on the internet. Those are long, so pasting one works as well.


func _init(look: MediaThemeStyle, pictures: MediaArtCache, rect: Rect2) -> void:
	super(look, pictures, rect)
	last = ["Capitals", "Paste", "Delete", "Clear", "Save"]
	placeholder = "Type or paste your key"
	most = 400
	_set_capitals(false)


func start_again() -> void:
	text = ""
	row = rows.size()
	column = last.find("Paste")
	_set_capitals(false)


func type(event: InputEventKey) -> bool:
	if event.pressed and event.is_command_or_control_pressed() and event.keycode == KEY_V:
		_paste()
		refresh()
		return true
	return super(event)


## Says how much there is, because reading a key aloud helps nobody.
func spoken_name() -> String:
	var key: String = last[column] if row == rows.size() else rows[row][column]
	return "%s. %d characters" % [key, text.length()]


func _use_last(key: String) -> void:
	match key:
		"Capitals":
			_set_capitals(rows[1] == rows[1].to_lower())
		"Paste":
			_paste()
		"Save":
			if not text.is_empty():
				entered.emit(text)
		_:
			super(key)


func _paste() -> void:
	var pasted: String = DisplayServer.clipboard_get().strip_edges()
	if not pasted.is_empty() and not pasted.contains("\n"):
		text = pasted.left(most)


func _set_capitals(wanted: bool) -> void:
	rows = ["1234567890", "qwertyuiop", "asdfghjkl-", "zxcvbnm_.~"]
	if wanted:
		for index: int in rows.size():
			rows[index] = rows[index].to_upper().replace("~", "@")
