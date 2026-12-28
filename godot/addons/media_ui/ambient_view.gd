@tool
class_name MediaAmbientView
extends Control
## The page behind every control. With `ambient` on, it takes the colors of the selected title.

const EXTENT: Vector2i = Vector2i(240, 135)

var style: MediaThemeStyle
var navigator: MediaNavigator

var _before: Texture2D
## From 0 to 1 while one picture replaces the other.
var _fade: float = 1.0:
	set(value):
		_fade = value
		queue_redraw()
var _fader: Tween


func _ready() -> void:
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	style.art.arrived.connect(refresh)
	refresh()


func refresh() -> void:
	if not style.ambient:
		return
	var id: String = navigator.library.backdrop_of(navigator.work)
	var wanted: Texture2D = style.art.picture(MediaArtCache.AMBIENT, id, EXTENT)
	if wanted == style.ambience or (wanted == null and not id.is_empty() and style.art.is_busy()):
		return
	_before = style.ambience
	style.ambience = wanted
	if _fader != null:
		_fader.kill()
	if style.fade_seconds <= 0.0:
		_fade = 1.0
		return
	_fade = 0.0
	_fader = create_tween()
	_fader.tween_property(self, "_fade", 1.0, style.fade_seconds * 2.0)


## Moves the change of color on, for previews that stop the clock.
func advance(seconds: float) -> void:
	if _fader != null and _fader.is_valid():
		_fader.custom_step(seconds)


func _draw() -> void:
	style.page(self, Rect2(Vector2.ZERO, size), _before, _fade)
