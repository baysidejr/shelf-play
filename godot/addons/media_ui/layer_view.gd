@tool
class_name MediaLayerView
extends MediaNodeView
## Images and text that never take focus.

const PLATE_PADDING: float = 24.0
const ALIGNMENTS: Dictionary[String, HorizontalAlignment] = {
	"left": HORIZONTAL_ALIGNMENT_LEFT,
	"center": HORIZONTAL_ALIGNMENT_CENTER,
	"right": HORIZONTAL_ALIGNMENT_RIGHT,
}
## The menu button of a controller, which is drawn because its sign is tiny in most typefaces.
const LINES: String = "≡"
## Up and Down, which are drawn too.
const UP_DOWN: String = "↕"
const KEY_NAMES: Dictionary[String, Array] = {
	"ok": ["A", "OK"], "back": ["B", "Back"], "play": ["X", "Play"], "menu": [LINES, "Menu"],
	"chapter": [UP_DOWN, UP_DOWN],
}
const KEY_SIZE: float = 40.0
## The parts of a wallpaper that text can stand on: its top, its bottom and its left half.
const TOP_SHADE: float = 240.0
const BOTTOM_SHADE: float = 0.6
const LEFT_SHADE: float = 0.88
## A box wider than this shows the wide artwork, and any other one the cover.
const WIDE: float = 1.5
## How far a cover stays from the edges when it stands in for a missing backdrop.
const COVER_MARGIN: float = 64.0
## Where it stands on a wallpaper: at the right, below the clock and above what most pages have there.
const COVER_TOP: float = 136.0
const COVER_BOTTOM: float = 540.0
const COVER_RIGHT: float = 80.0
const CLOCK_SECONDS: float = 1.0
## Lets a backdrop run out into the page at its left and at its bottom.
const FADE: String = """
shader_type canvas_item;
void fragment() {
	COLOR.a *= smoothstep(0.0, 0.45, UV.x) * smoothstep(0.0, 0.5, 1.0 - UV.y);
}
"""

## The picture that has faded in, or is doing so, as its source and ID.
var _shown: String = ""
var _fade: float = 0.0:
	set(value):
		_fade = value
		queue_redraw()
var _fader: Tween
## Only on a backdrop. A tall cover that stands in for one keeps its edges.
var _edges: ShaderMaterial


func _ready() -> void:
	super()
	if data.get("preset") == "backdrop":
		var shader: Shader = Shader.new()
		shader.code = FADE
		var fade: ShaderMaterial = ShaderMaterial.new()
		fade.shader = shader
		_edges = fade
		material = fade
	if data.get("bind") == "clock.time":
		var clock: Timer = Timer.new()
		clock.wait_time = CLOCK_SECONDS
		clock.autostart = true
		clock.timeout.connect(_tell_time)
		add_child(clock)


## Draws again only when the minute changed.
func _tell_time() -> void:
	if accessibility_name != spoken_name():
		refresh()


func advance(seconds: float) -> void:
	super(seconds)
	if _fader != null and _fader.is_valid():
		_fader.custom_step(seconds)


## The picture for what is on screen now, or `null` until it arrives.
func current_picture() -> Texture2D:
	var wanted: String = _wanted()
	return picture(wanted.get_slice("/", 0), wanted.get_slice("/", 1), size, _is_box())


## The source and ID of `current_picture`, or nothing until it arrives.
func shown_picture() -> String:
	return "" if current_picture() == null else _wanted()


func _wanted() -> String:
	if data.has("assetId"):
		return "%s/%s" % [MediaArtCache.THEME, data["assetId"]]
	var library: MediaLibraryView = navigator.library
	var id: String = library.backdrop_of(navigator.work)
	var cover: String = library.art_of(navigator.work)
	if _is_box() and size.aspect() < WIDE and not cover.is_empty():
		id = cover
	return "%s/%s" % [MediaArtCache.LIBRARY, id]


## Whether it shows all of a picture from the library, and not a scene behind the page.
func _is_box() -> bool:
	return not data.has("assetId") and not data.get("preset") in ["backdrop", "wallpaper"]


func _draw_picture(rect: Rect2) -> void:
	if data.get("preset") == "surface":
		style.surface(self, rect, fill(style.card), radius())
		return
	if not data.get("preset") in ["backdrop", "wallpaper"]:
		style.panel(self, rect, fill(style.card), radius())
	var texture: Texture2D = current_picture()
	var showing: String = shown_picture()
	if _shown != showing:
		_shown = showing
		_begin_fade()
	if texture == null:
		# Never the old picture under a new title.
		return
	var is_cover: bool = not _is_box() and texture.has_meta(MediaArtCache.SOFT)
	if data.get("preset") == "backdrop":
		material = null if is_cover else _edges
		if is_cover:
			_draw_cover_as_backdrop(rect, texture)
			return
	if data.get("preset") != "wallpaper":
		style.cover(self, rect, texture, radius(), _fade)
		return
	if is_cover:
		draw_texture_rect(
			texture.get_meta(MediaArtCache.SOFT), rect, false, Color(1.0, 1.0, 1.0, _fade))
	else:
		draw_texture_rect(texture, rect, false, Color(1.0, 1.0, 1.0, _fade))
	style.shade_wallpaper(self, texture, "top", style.top_scrim,
		Rect2(0.0, 0.0, rect.size.x, TOP_SHADE), _fade)
	style.shade_wallpaper(self, texture, "left", style.left_scrim,
		Rect2(0.0, 0.0, rect.size.x * LEFT_SHADE, rect.size.y), _fade)
	var bottom: float = rect.size.y * BOTTOM_SHADE
	style.shade_wallpaper(self, texture, "bottom", style.bottom_scrim,
		Rect2(0.0, rect.size.y - bottom, rect.size.x, bottom), _fade)
	if is_cover:
		_draw_at_right(Rect2(rect.size.x / 2.0, COVER_TOP, rect.size.x / 2.0 - COVER_RIGHT,
			minf(COVER_BOTTOM, rect.size.y - COVER_MARGIN) - COVER_TOP), texture)


## The soft colors run out into the page, and the cover stands whole at the right.
func _draw_cover_as_backdrop(rect: Rect2, texture: Texture2D) -> void:
	var clear: Color = Color(1.0, 1.0, 1.0, 0.0)
	draw_polygon(
		[rect.position, Vector2(rect.end.x, rect.position.y), rect.end,
			Vector2(rect.position.x, rect.end.y)],
		[clear, Color(1.0, 1.0, 1.0, _fade), clear, clear],
		[Vector2.ZERO, Vector2.RIGHT, Vector2.ONE, Vector2.DOWN],
		texture.get_meta(MediaArtCache.SOFT))
	_draw_at_right(rect.grow(-COVER_MARGIN), texture)


func _draw_at_right(room: Rect2, texture: Texture2D) -> void:
	var whole: Vector2 = texture.get_size()
	whole *= minf(room.size.x / whole.x, room.size.y / whole.y)
	style.picture(self, Rect2(
		Vector2(room.end.x - whole.x, room.get_center().y - whole.y / 2.0), whole),
		texture, radius(), _fade)


func _begin_fade() -> void:
	if _fader != null:
		_fader.kill()
	if style.fade_seconds <= 0.0:
		_fade = 1.0
		return
	_fade = 0.0
	_fader = create_tween()
	_fader.tween_property(self, "_fade", 1.0, style.fade_seconds)


func _draw() -> void:
	var rect: Rect2 = Rect2(Vector2.ZERO, size)
	if data["kind"] == "image":
		_draw_picture(rect)
		return
	if data.get("preset") == "hints":
		_draw_hints()
		return
	var value: String = data.get("label", bound_text())
	var side: HorizontalAlignment = ALIGNMENTS[data.get("align", "left")]
	match data.get("preset"):
		"title-plate":
			style.surface(self, rect, panel(style.card if style.is_light else Color.BLACK), radius())
			var inner: Rect2 = rect.grow_individual(-PLATE_PADDING, 0.0, -PLATE_PADDING, 0.0)
			style.text(self, inner, value, font_size(38), style.bold, style.ink, side, true)
		"caption":
			_draw_text(value, font_size(24), style.regular, style.muted, side)
		_:
			var is_plain: bool = data.get("bind") in ["selection.summary", "selection.facts"]
			_draw_text(value, font_size(34), style.regular if is_plain else style.bold, style.ink, side)


## Each key in a circle or a pill, and what it does.
func _draw_hints() -> void:
	var text_size: int = font_size(24)
	var widths: Array[float] = []
	var total: float = 0.0
	var found: Array[Array] = navigator.hints()
	for hint: Array in found:
		var key_name: String = _key_name(hint)
		widths.append(maxf(KEY_SIZE, style.bold.get_string_size(
			key_name, HORIZONTAL_ALIGNMENT_LEFT, -1, 22).x + 24.0))
		total += widths[-1] + 12.0 + _width(hint, text_size) + 36.0
	var x: float = 0.0 if data.get("align", "left") == "left" else size.x - total + 36.0
	var y: float = (size.y - KEY_SIZE) / 2.0
	for index: int in found.size():
		var key: Rect2 = Rect2(x, y, widths[index], KEY_SIZE)
		style.surface(self, key, style.ink, int(KEY_SIZE / 2.0))
		if _key_name(found[index]) == LINES:
			for line: int in 3:
				draw_rect(Rect2(key.get_center() + Vector2(-9.0, line * 7.0 - 8.5), Vector2(18.0, 3.0)),
					style.background)
		elif _key_name(found[index]) == UP_DOWN:
			for way: float in [-1.0, 1.0]:
				var tip: Vector2 = key.get_center() + Vector2(0.0, way * 12.0)
				draw_colored_polygon([tip, tip + Vector2(8.0, way * -9.0), tip + Vector2(-8.0, way * -9.0)],
					style.background)
		else:
			style.text(self, key, _key_name(found[index]), 22, style.bold, style.background,
				HORIZONTAL_ALIGNMENT_CENTER, true)
		x = key.end.x + 12.0
		var width: float = _width(found[index], text_size)
		style.text(self, Rect2(x, 0.0, width + 4.0, size.y), str(found[index][1]), text_size,
			style.regular, style.ink, HORIZONTAL_ALIGNMENT_LEFT, true)
		x += width + 36.0


func _key_name(hint: Array) -> String:
	return KEY_NAMES[hint[0]][0 if MediaRemoteInput.uses_controller else 1]


func _width(hint: Array, text_size: int) -> float:
	return ceilf(style.regular.get_string_size(
		str(hint[1]), HORIZONTAL_ALIGNMENT_LEFT, -1, text_size).x)


func _draw_text(value: String, text_size: int, font: Font, color: Color, side: HorizontalAlignment) -> void:
	var rect: Rect2 = Rect2(Vector2.ZERO, size)
	var anchor: String = data.get("anchor", "top")
	if anchor != "top":
		var block: TextParagraph = MediaThemeStyle.paragraph(value, size.x, text_size, font, side)
		var line: float = font.get_height(text_size)
		var lines: int = mini(block.get_line_count(), maxi(1, floori(size.y / line)))
		var free: float = maxf(0.0, size.y - lines * line)
		rect.position.y = free if anchor == "bottom" else free / 2.0
		rect.size.y -= rect.position.y - 1.0
	style.text(self, rect, value, text_size, font, color, side)
