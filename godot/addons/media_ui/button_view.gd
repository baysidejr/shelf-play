@tool
class_name MediaButtonView
extends MediaNodeView
## One action. A button with a binding also shows the bound value.

const PADDING: float = 24.0
const ICON: float = 44.0
const LOW: float = 176.0
const EDGE: float = 2.0


func spoken_name() -> String:
	var spoken: String = data.get("accessibleName", data["label"])
	var subject: String = bound_text()
	if data["action"] == "launch_selection":
		subject = navigator.library.title_of(navigator.work)
		if _installs():
			spoken = _label()
	return spoken if subject.is_empty() else "%s, %s" % [spoken, subject]


func _draw() -> void:
	modulate.a = 0.45 if navigator.is_disabled(str(data["id"])) else 1.0
	var rect: Rect2 = lifted(Rect2(Vector2.ZERO, size))
	var round: bool = data.get("preset") == "glow-circle"
	var corners: int = int(rect.size.x / 2.0) if round else radius()
	style.shadow(self, rect, corners, focus_amount)
	match data.get("preset"):
		"glow-circle":
			_draw_circle(rect)
		"status":
			_draw_status(rect)
		"outline":
			style.surface(self, rect, Color(style.ink, 0.3), radius())
			style.surface(self, rect.grow(-EDGE), panel(style.card), maxi(0, radius() - int(EDGE)))
			_draw_label(rect)
		_:
			# It has no smaller text, so its color can be stronger than `panel` allows.
			var color: Color = fill(style.strong)
			if data.has("fill"):
				color = Color(MediaThemeStyle.readable_panel(color, style.ink), color.a)
			style.panel(self, rect, color, radius())
			_draw_label(rect, style.ink if data.has("fill") else style.on_strong)
	if is_focused():
		style.ring(self, rect, corners)


func _draw_circle(rect: Rect2) -> void:
	draw_texture_rect(style.glow, rect.grow(rect.size.x * (0.35 + 0.2 * focus_amount)), false)
	draw_circle(rect.get_center(), rect.size.x / 2.0, fill(style.accent), true, -1.0, true)
	MediaGlyphs.paint(self, _glyph(), rect.get_center(), rect.size.x * 0.2, Color.WHITE)


## The label and the value stand at the bottom, over the artwork of the title that is meant.
func _draw_status(rect: Rect2) -> void:
	style.panel(self, rect, panel(style.card), radius())
	var inner: Rect2 = rect.grow(-PADDING)
	var value_size: int = font_size(28)
	var art: Texture2D = null
	if data.get("bind") == "selection.next":
		art = picture(MediaArtCache.LIBRARY,
			navigator.library.backdrop_of(navigator.library.next_after(navigator.work)), size)
	if art != null and art.has_meta(MediaArtCache.SOFT):
		# A cover stands whole at the right, and the text ends before it.
		inner.size.x -= rect.size.y * art.get_size().aspect()
	elif size.y < LOW:
		# A low card has its icon beside the text instead of above it.
		inner.size.x -= ICON + 8.0
	var value: TextParagraph = MediaThemeStyle.paragraph(
		bound_text(), inner.size.x, value_size, style.bold, HORIZONTAL_ALIGNMENT_LEFT)
	var line: float = style.bold.get_height(value_size)
	var label_height: float = style.regular.get_height(22)
	var fitting: int = clampi(floori((inner.size.y + PADDING / 2.0 - label_height - 4.0) / line), 1, 2)
	var value_height: float = line * mini(value.get_line_count(), fitting)
	var top: float = inner.end.y - value_height - label_height - 4.0
	if art != null:
		style.cover(self, rect, art, radius(), 1.0, rect, Vector2(1.0, 0.5))
		if not art.has_meta(MediaArtCache.SOFT):
			style.shade(self, rect, top, radius())
	else:
		var center: Vector2 = Vector2(rect.end.x - PADDING - ICON / 2.0, inner.position.y + ICON / 2.0)
		MediaGlyphs.paint(self, _glyph(), center, ICON * 0.36, style.muted)
	var inks: Array[Color] = style.inks(art != null)
	style.text(self, Rect2(inner.position.x, top, inner.size.x, label_height + 1.0),
		str(data["label"]), 22, style.regular, inks[1])
	style.text(self, Rect2(inner.position.x, inner.end.y - value_height, inner.size.x,
		value_height + 1.0), bound_text(), value_size, style.bold, inks[0])


func _draw_label(rect: Rect2, color: Color = style.ink) -> void:
	style.text(self, rect.grow_individual(-PADDING, 0.0, -PADDING, 0.0), _label(),
		font_size(28), style.bold, color, HORIZONTAL_ALIGNMENT_CENTER, true)


## Play installs a game that is not on this computer.
func _installs() -> bool:
	return data["action"] == "launch_selection" and navigator.library.can_install(navigator.work)


func _label() -> String:
	return navigator.library.progress.get(navigator.work, "Install") if _installs() else str(data["label"])


func _glyph() -> String:
	if _installs():
		return "download"
	return data.get("glyph", MediaGlyphs.OF_ACTION.get(str(data["action"]), "play"))
