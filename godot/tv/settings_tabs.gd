class_name SettingsTabs
extends StorePart
## The pages of Settings. Moving along them shows each one.

signal moved

const ROW: float = 76.0
const GAP: float = 8.0
const PADDING: float = 24.0
const MARK: float = 6.0

var names: Array[String] = []
var place: int = 0


func press(input: String) -> bool:
	if not input in ["up", "down"]:
		return false
	var next: int = clampi(place + (1 if input == "down" else -1), 0, names.size() - 1)
	if next != place:
		place = next
		refresh()
		moved.emit()
	return true


func spoken_name() -> String:
	return names[place]


func _draw() -> void:
	for index: int in names.size():
		var rect: Rect2 = Rect2(0.0, index * (ROW + GAP), size.x, ROW)
		var is_current: bool = index == place
		if is_current:
			style.surface(self, rect, style.card, style.corner)
			style.surface(self, Rect2(rect.position + Vector2(0.0, 18.0), Vector2(MARK, ROW - 36.0)),
				style.accent, 3)
		style.text(self, rect.grow_individual(-PADDING, 0.0, -PADDING, 0.0), names[index],
			font_size(30), style.bold if is_current else style.regular,
			style.TEXT if is_current else style.MUTED_TEXT, HORIZONTAL_ALIGNMENT_LEFT, true)
		if is_current and has_focus():
			style.ring(self, rect, style.corner)
