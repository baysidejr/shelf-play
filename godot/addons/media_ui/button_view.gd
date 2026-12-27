@tool
class_name MediaButtonView
extends MediaNodeView
## One action. A button with a binding also shows the bound value.

const PADDING: float = 24.0


func spoken_name() -> String:
	var spoken: String = data.get("accessibleName", data["label"])
	var subject: String = bound_text()
	if data["action"] == "launch_selection":
		subject = navigator.library.title_of(navigator.work)
	return spoken if subject.is_empty() else "%s, %s" % [spoken, subject]


func _draw() -> void:
	modulate.a = 0.45 if navigator.is_disabled(str(data["id"])) else 1.0
	var rect: Rect2 = lifted(Rect2(Vector2.ZERO, size))
	match data.get("preset"):
		"glow-circle":
			_draw_circle(rect)
		"status":
			_draw_status(rect)
		"outline":
			style.surface(self, rect, panel(style.background), radius())
			_draw_label(rect)
		_:
			style.surface(self, rect, panel(MediaThemeStyle.readable(style.accent)), radius())
			_draw_label(rect)
	if is_focused():
		var round: bool = data.get("preset") == "glow-circle"
		style.ring(self, rect, int(size.x / 2.0) if round else radius())


func _draw_circle(rect: Rect2) -> void:
	draw_texture_rect(style.glow, rect.grow(rect.size.x * 0.45), false)
	draw_circle(rect.get_center(), rect.size.x / 2.0, fill(style.accent), true, -1.0, true)
	_draw_glyph(rect.get_center(), rect.size.x * 0.2, str(data.get("glyph", "play")))


func _draw_status(rect: Rect2) -> void:
	style.surface(self, rect, panel(style.card), radius())
	var inner: Rect2 = rect.grow(-PADDING)
	var used: float = style.text(self, inner, str(data["label"]), 24, style.regular,
		style.MUTED_TEXT)
	var below: Rect2 = inner.grow_individual(0.0, -used - 12.0, 0.0, 0.0)
	style.text(self, below, bound_text(), font_size(28), style.bold)


func _draw_label(rect: Rect2) -> void:
	style.text(self, rect.grow_individual(-PADDING, 0.0, -PADDING, 0.0), str(data["label"]),
		font_size(28), style.bold, style.TEXT, HORIZONTAL_ALIGNMENT_CENTER, true)


func _draw_glyph(center: Vector2, reach: float, glyph: String) -> void:
	match glyph:
		"disc":
			draw_circle(center, reach, Color.WHITE, false, reach * 0.35, true)
		"cartridge":
			draw_rect(Rect2(center - Vector2(reach, reach), Vector2(reach, reach) * 2.0), Color.WHITE)
		"settings":
			for row: int in [-1, 0, 1]:
				var middle: Vector2 = center + Vector2(0.0, row * reach * 0.7)
				draw_line(middle - Vector2(reach, 0.0), middle + Vector2(reach, 0.0), Color.WHITE,
					reach * 0.25)
		_:
			# The triangle is nudged right so it looks centered.
			var points: PackedVector2Array = [
				center + Vector2(-0.7, -1.0) * reach,
				center + Vector2(1.1, 0.0) * reach,
				center + Vector2(-0.7, 1.0) * reach,
			]
			draw_colored_polygon(points, Color.WHITE)
			if glyph == "next":
				draw_line(center + Vector2(1.2, -1.0) * reach, center + Vector2(1.2, 1.0) * reach,
					Color.WHITE, reach * 0.25)
