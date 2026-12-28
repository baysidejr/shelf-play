@tool
class_name MediaNavigationView
extends MediaNodeView
## The top bar. The current section stays underlined while focus is elsewhere.

const SPACING: float = 20.0
const PADDING: float = 24.0
const UNDERLINE: float = 4.0


func spoken_name() -> String:
	var key: String = navigator.key_of(str(data["id"]))
	for item: Dictionary in data["items"]:
		if item["destination"] == key:
			return item["label"]
	return ""


func _draw() -> void:
	var key: String = navigator.key_of(str(data["id"]))
	var text_size: int = font_size(28)
	var x: float = 0.0
	for item: Dictionary in data["items"]:
		var label: String = item["label"]
		var width: float = style.bold.get_string_size(
			label, HORIZONTAL_ALIGNMENT_LEFT, -1, text_size).x + PADDING * 2.0
		var rect: Rect2 = Rect2(x, 0.0, width, size.y)
		var is_here: bool = item["destination"] == navigator.screen
		var is_at: bool = is_focused() and item["destination"] == key
		style.text(self, rect, label, text_size, style.bold,
			style.ink if is_here or is_at else style.muted, HORIZONTAL_ALIGNMENT_CENTER, true)
		if is_here:
			style.surface(self, Rect2(x + PADDING, size.y - UNDERLINE, width - PADDING * 2.0, UNDERLINE),
				style.accent, int(UNDERLINE / 2.0))
		if is_at:
			style.ring(self, rect, style.corner)
		x += width + SPACING
