@tool
class_name MediaLayerView
extends MediaNodeView
## Images and text that never take focus.

const PLATE_PADDING: float = 24.0

## The picture that has faded in, or is doing so, as its source and ID.
var _shown: String = ""
var _fade: float = 0.0:
	set(value):
		_fade = value
		queue_redraw()
var _fader: Tween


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
	style.surface(self, rect, fill(style.card), radius())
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
	match data.get("preset"):
		"title-plate":
			style.surface(self, rect, panel(Color.BLACK), radius())
			var inner: Rect2 = rect.grow_individual(-PLATE_PADDING, 0.0, -PLATE_PADDING, 0.0)
			style.text(self, inner, value, font_size(38), style.bold, style.TEXT,
				HORIZONTAL_ALIGNMENT_LEFT, true)
		"caption":
			style.text(self, rect, value, font_size(24), style.regular, style.MUTED_TEXT)
		_:
			var is_summary: bool = data.get("bind") == "selection.summary"
			var font: Font = style.regular if is_summary else style.bold
			style.text(self, rect, value, font_size(34), font)
