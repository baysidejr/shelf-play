@tool
class_name MediaNodeView
extends Control
## Base for one component on a screen. It draws what the navigator says and decides nothing.

## A place in the drawing order after every other control.
const LAST: int = 10000

var data: Dictionary
var style: MediaThemeStyle
var navigator: MediaNavigator
## 0 when unfocused, 1 when fully focused.
var focus_amount: float = 0.0:
	set(value):
		focus_amount = value
		queue_redraw()

var _tween: Tween


static func create(node: Dictionary, look: MediaThemeStyle, nav: MediaNavigator) -> MediaNodeView:
	var view: MediaNodeView
	match node["kind"]:
		"button":
			view = MediaButtonView.new()
		"collection", "gallery":
			view = MediaTimelineView.new() if MediaNavigator.is_timeline(node) \
				else MediaCollectionView.new()
		"navigation":
			view = MediaNavigationView.new()
		"reader":
			view = MediaReaderView.new()
		_:
			view = MediaLayerView.new()
	view.data = node
	view.style = look
	view.navigator = nav
	view.name = node["id"]
	var rect: Array = node["rect"]
	view.position = Vector2(float(rect[0]), float(rect[1]))
	view.size = Vector2(float(rect[2]), float(rect[3]))
	return view


func _ready() -> void:
	style.art.arrived.connect(queue_redraw)
	draw.connect(_put_in_order)
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	if MediaThemeCatalog.DATA["components"][data["kind"]]["focusable"]:
		focus_mode = Control.FOCUS_ALL
	refresh()


## Called after every input, once the navigator has settled.
func refresh() -> void:
	accessibility_name = spoken_name()
	queue_redraw()


## The outline and the shadow of the focused control lie over what is beside it. A z index would
## also put it over sheets and other pages. Godot numbers the controls again when it adds them, so
## this waits until they draw.
func _put_in_order() -> void:
	RenderingServer.canvas_item_set_draw_index(
		get_canvas_item(), LAST if is_focused() else get_index())


## What a screen reader says for this control.
func spoken_name() -> String:
	return str(data.get("label", bound_text()))


func set_focused(focused: bool) -> void:
	if _tween != null:
		_tween.kill()
	var target: float = 1.0 if focused else 0.0
	if focused and focus_mode != Control.FOCUS_NONE:
		grab_focus()
	if style.focus_seconds <= 0.0:
		focus_amount = target
		return
	_tween = create_tween().set_trans(style.transition).set_ease(style.easing)
	_tween.tween_property(self, "focus_amount", target, style.focus_seconds)


## Moves the focus animation on, for previews that stop the clock.
func advance(seconds: float) -> void:
	if _tween != null and _tween.is_valid():
		_tween.custom_step(seconds)


## Shows one moment of the focus animation and stays there.
func hold_focus(seconds: float) -> void:
	set_focused(true)
	advance(seconds)
	if _tween != null and _tween.is_valid():
		_tween.pause()


func is_focused() -> bool:
	return navigator.focus == str(data["id"])


func bound_text() -> String:
	return navigator.library.text(str(data.get("bind", "")), navigator.work, navigator.event)


## The picture for a rectangle of this control, once it is ready. See `MediaArtCache.picture`.
func picture(source: String, id: String, extent: Vector2, is_whole: bool = false) -> Texture2D:
	var zoom: Vector2 = get_viewport_transform().get_scale() * get_global_transform().get_scale()
	return style.art.picture(source, id, Vector2i((extent * zoom).ceil()), is_whole)


func radius() -> int:
	return data.get("radius", style.corner)


func fill(fallback: Color) -> Color:
	return Color(Color(str(data["fill"])) if data.has("fill") else fallback, opacity())


## `fill` for a surface with text on it. A color chosen for this control is darkened if it must be.
func panel(fallback: Color) -> Color:
	var color: Color = fill(fallback)
	return Color(MediaThemeStyle.readable_panel(color, style.muted), color.a) \
		if data.has("fill") else color


func opacity() -> float:
	return float(data.get("opacity", 100)) / 100.0


func font_size(fallback: int) -> int:
	var chosen: int = data.get("fontSize", fallback)
	return roundi(chosen * style.text_scale)


## The rectangle after the focus lift.
func lifted(rect: Rect2) -> Rect2:
	var more: Vector2 = rect.size * style.grow * focus_amount / 2.0
	return Rect2(rect.position - Vector2(0.0, style.lift * focus_amount), rect.size) \
		.grow_individual(more.x, more.y, more.x, more.y)
