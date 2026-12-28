@tool
class_name MediaNavigationView
extends MediaNodeView
## The top bar. The current section stays underlined while focus is elsewhere.

const SPACING: float = 20.0
const PADDING: float = 24.0
const UNDERLINE: float = 4.0
const LABEL: float = 44.0


func spoken_name() -> String:
	var key: String = navigator.key_of(str(data["id"]))
	for item: Dictionary in data["items"]:
		if item["destination"] == key:
			return item["label"]
	return ""


func _draw() -> void:
	if data.get("preset") == "icons":
		_draw_icons()
	else:
		_draw_words()


## Round buttons. The one in focus says its name below, or above at the bottom of the screen.
func _draw_icons() -> void:
	var key: String = navigator.key_of(str(data["id"]))
	var items: Array = data["items"]
	var gap: float = (size.x - items.size() * size.y) / maxf(1.0, items.size() - 1.0)
	for index: int in items.size():
		var item: Dictionary = items[index]
		var rect: Rect2 = Rect2(index * (size.y + gap), 0.0, size.y, size.y)
		var is_here: bool = item["destination"] == navigator.screen
		var is_at: bool = is_focused() and item["destination"] == key
		if is_at:
			rect = lifted(rect)
			style.shadow(self, rect, int(rect.size.x / 2.0), focus_amount)
		style.surface(self, rect, style.ink if is_here else Color(style.card, 0.92),
			int(rect.size.x / 2.0))
		MediaGlyphs.paint(self, _glyph_of(str(item["destination"])), rect.get_center(),
			rect.size.x * 0.24, style.background if is_here else style.ink)
		if is_at:
			style.ring(self, rect, int(rect.size.x / 2.0))
			_draw_label(str(item["label"]), rect)


func _draw_label(label: String, under: Rect2) -> void:
	var text_size: int = font_size(24)
	var width: float = style.bold.get_string_size(
		label, HORIZONTAL_ALIGNMENT_LEFT, -1, text_size).x + 36.0
	var edge: float = style.focus_gap + style.focus_width + 12.0
	var is_low: bool = position.y + size.y > get_parent_area_size().y * 0.8
	var y: float = under.position.y - edge - LABEL if is_low else under.end.y + edge
	var rect: Rect2 = Rect2(under.get_center().x - width / 2.0, y, width, LABEL)
	# Never past the left edge of the page.
	rect.position.x = maxf(rect.position.x, 24.0 - position.x)
	style.surface(self, rect, style.card, int(LABEL / 2.0))
	style.text(self, rect, label, text_size, style.bold, style.ink, HORIZONTAL_ALIGNMENT_CENTER, true)


static func _glyph_of(destination: String) -> String:
	return {"cartridges": "cartridge"}.get(destination, destination)


func _draw_words() -> void:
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
