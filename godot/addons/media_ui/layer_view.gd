@tool
class_name MediaLayerView
extends MediaNodeView
## Images and text that never take focus.

const PLATE_PADDING: float = 24.0


func _draw() -> void:
	var rect: Rect2 = Rect2(Vector2.ZERO, size)
	if data["kind"] == "image":
		# Artwork loading arrives with the asset cache. Until then this is the missing-art surface.
		style.surface(self, rect, fill(style.card), radius())
		return
	var value: String = data.get("label", bound_text())
	match data.get("preset"):
		"title-plate":
			style.surface(self, rect, fill(Color.BLACK), radius())
			var inner: Rect2 = rect.grow_individual(-PLATE_PADDING, 0.0, -PLATE_PADDING, 0.0)
			style.text(self, inner, value, font_size(38), style.bold, style.TEXT,
				HORIZONTAL_ALIGNMENT_LEFT, true)
		"caption":
			style.text(self, rect, value, font_size(24), style.regular, style.MUTED_TEXT)
		_:
			var is_summary: bool = data.get("bind") == "selection.summary"
			var font: Font = style.regular if is_summary else style.bold
			style.text(self, rect, value, font_size(34), font)
