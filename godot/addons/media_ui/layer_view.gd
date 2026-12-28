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


func _ready() -> void:
	super()
	if data.get("preset") == "backdrop":
		var shader: Shader = Shader.new()
		shader.code = FADE
		var fade: ShaderMaterial = ShaderMaterial.new()
		fade.shader = shader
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
	return picture(wanted.get_slice("/", 0), wanted.get_slice("/", 1), size)


## The source and ID of `current_picture`, or nothing until it arrives.
func shown_picture() -> String:
	return "" if current_picture() == null else _wanted()


func _wanted() -> String:
	if data.has("assetId"):
		return "%s/%s" % [MediaArtCache.THEME, data["assetId"]]
	return "%s/%s" % [MediaArtCache.LIBRARY, navigator.library.backdrop_of(navigator.work)]


func _draw_picture(rect: Rect2) -> void:
	if data.get("preset") != "backdrop":
		style.panel(self, rect, fill(style.card), radius())
	var texture: Texture2D = current_picture()
	var showing: String = shown_picture()
	if _shown != showing:
		_shown = showing
		_begin_fade()
	if texture == null:
		# Never the old picture under a new title.
		return
	style.picture(self, rect, texture, radius(), _fade)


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
	var value: String = data.get("label", bound_text())
	var side: HorizontalAlignment = ALIGNMENTS[data.get("align", "left")]
	match data.get("preset"):
		"title-plate":
			style.surface(self, rect, panel(Color.BLACK), radius())
			var inner: Rect2 = rect.grow_individual(-PLATE_PADDING, 0.0, -PLATE_PADDING, 0.0)
			style.text(self, inner, value, font_size(38), style.bold, style.ink, side, true)
		"caption":
			_draw_text(value, font_size(24), style.regular, style.muted, side)
		_:
			var is_summary: bool = data.get("bind") == "selection.summary"
			_draw_text(value, font_size(34), style.regular if is_summary else style.bold, style.ink, side)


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
