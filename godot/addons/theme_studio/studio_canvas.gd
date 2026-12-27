@tool
class_name StudioCanvas
extends Control
## The page being designed. Reports what the pointer did and changes nothing itself.

signal picked(node_id: String)
## A control was added to the selection, or taken out of it.
signal toggled(node_id: String)
## New rectangles by ID.
signal placed(rects: Dictionary[String, Array])
signal linked(from: String, direction: String, to: String)
signal added(kind: String, position: Vector2)

enum Drag { NONE, MOVE, RESIZE, LINK }

const MARGIN: float = 48.0
const GRID: float = 8.0
const SMALLEST: float = 16.0
## Pointer travel, in screen pixels, before a click becomes a drag.
const SLOP: float = 4.0
const HANDLE: float = 5.0
const NUB: float = 7.0
const NUB_OFFSET: float = 24.0
const REACH: float = 9.0
const SELECTION: Color = Color("#4da3ff")
const LINK: Color = Color("#ffb347")
const FAINT_LINK: Color = Color(1.0, 0.7, 0.28, 0.45)
const PROBLEM: Color = Color("#ff5c5c")
const GUIDE: Color = Color(1.0, 1.0, 1.0, 0.18)
const ARROWS: Dictionary[String, Vector2] = {
	"up": Vector2.UP, "down": Vector2.DOWN, "left": Vector2.LEFT, "right": Vector2.RIGHT
}

## Pictures for the page. Set before `show_screen`.
var art: MediaArtCache
var show_links: bool = true:
	set(value):
		show_links = value
		_overlay.queue_redraw()

var _page: Control = Control.new()
var _back: ColorRect = ColorRect.new()
var _overlay: Control = Control.new()
var _nodes: Array = []
var _views: Dictionary[String, MediaNodeView] = {}
var _initial: String = ""
var _selected: String = ""
## Controls selected along with `_selected`.
var _others: Array[String] = []
## Controls that the remote cannot reach.
var _stranded: Array[String] = []

var _drag: Drag = Drag.NONE
var _pressed_at: Vector2
var _pointer: Vector2
var _moved: bool = false
var _start_rect: Rect2
var _start_others: Dictionary[String, Rect2] = {}
## Which edges a resize moves: -1, 0 or 1 on each axis.
var _edges: Vector2
var _direction: String = ""


func _init() -> void:
	clip_contents = true
	focus_mode = Control.FOCUS_ALL
	for child: Control in [_page, _overlay]:
		child.mouse_filter = Control.MOUSE_FILTER_IGNORE
		add_child(child)
	_back.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_back.size = StudioKit.PAGE
	_page.add_child(_back)
	_page.size = StudioKit.PAGE
	_overlay.draw.connect(_draw_overlay)
	resized.connect(_fit)


func show_screen(
	document: Dictionary,
	screen_id: String,
	selected: String,
	others: Array[String],
	stranded: Array[String],
	projection: Dictionary,
	focus_ms: float
) -> void:
	for view: MediaNodeView in _views.values():
		view.queue_free()
	_views.clear()
	var screen: Dictionary = StudioMerge.find(document["screens"], screen_id)
	_nodes = screen["nodes"]
	_initial = screen["initial"]
	_selected = selected
	_others = others
	_stranded = stranded
	var style: MediaThemeStyle = MediaThemeStyle.new(document, false)
	style.art = art
	# Every edit redraws the page, so pictures appear at once instead of fading in each time.
	style.fade_seconds = 0.0
	_back.color = style.background
	var opened: Dictionary = document.duplicate()
	opened["entry"] = screen_id
	var navigator: MediaNavigator = MediaNavigator.new(opened, MediaLibraryView.new(projection))
	# Nothing on the page has focus while it is being designed, unless its motion is on show.
	navigator.focus = selected if focus_ms > 0.0 else ""
	for node: Dictionary in _nodes:
		var view: MediaNodeView = MediaNodeView.create(node, style, navigator)
		_page.add_child(view)
		view.focus_mode = Control.FOCUS_NONE
		_views[node["id"]] = view
		if node["id"] == navigator.focus and StudioKit.can_focus(node):
			view.hold_focus(focus_ms / 1000.0)
	_fit()


## Where a point on the page appears in this control.
func to_screen(point: Vector2) -> Vector2:
	return _page.position + point * _page.scale


## Where a handle of the selected control appears: a direction name, or edges such as (1, 1).
func link_nub(direction: String) -> Vector2:
	var rect: Rect2 = _on_screen(_rect_of(_selected))
	var arrow: Vector2 = ARROWS[direction]
	return rect.get_center() + arrow * (rect.size / 2.0 + Vector2(NUB_OFFSET, NUB_OFFSET))


func resize_handle(edges: Vector2) -> Vector2:
	var rect: Rect2 = _on_screen(_rect_of(_selected))
	return rect.get_center() + edges * rect.size / 2.0


func _fit() -> void:
	var room: Vector2 = (size - Vector2(MARGIN, MARGIN) * 2.0).max(Vector2.ONE)
	var zoom: float = minf(room.x / StudioKit.PAGE.x, room.y / StudioKit.PAGE.y)
	_page.scale = Vector2(zoom, zoom)
	_page.position = ((size - StudioKit.PAGE * zoom) / 2.0).floor()
	_overlay.size = size
	_overlay.queue_redraw()


func _gui_input(event: InputEvent) -> void:
	if event is InputEventMouseButton:
		var click: InputEventMouseButton = event
		if click.button_index == MOUSE_BUTTON_LEFT:
			accept_event()
			if click.pressed:
				grab_focus()
				_press(click.position, click.shift_pressed)
			else:
				_release()
	elif event is InputEventMouseMotion and _drag != Drag.NONE:
		var motion: InputEventMouseMotion = event
		accept_event()
		_follow(motion.position, motion.alt_pressed)
	elif event.is_action_pressed("ui_cancel") and _drag != Drag.NONE:
		accept_event()
		_drag = Drag.NONE
		_place(_start_rect)
		_place_others(Vector2.ZERO)


func _press(point: Vector2, extend: bool) -> void:
	_pressed_at = point
	_pointer = point
	_moved = false
	if extend:
		var extra: String = _node_at(point)
		if not extra.is_empty():
			toggled.emit(extra)
		return
	if not _selected.is_empty() and _others.is_empty():
		if StudioKit.can_focus(_node(_selected)):
			for direction: String in ARROWS:
				if point.distance_to(link_nub(direction)) <= REACH:
					_drag = Drag.LINK
					_direction = direction
					return
		for edges: Vector2 in _corners_and_sides():
			if point.distance_to(resize_handle(edges)) <= REACH:
				_begin(Drag.RESIZE)
				_edges = edges
				return
	var hit: String = _node_at(point)
	# Pressing on one of several selected controls may be the start of moving them all.
	if hit != _selected and not _others.has(hit):
		picked.emit(hit)
	if not hit.is_empty():
		_begin(Drag.MOVE)


func _begin(kind: Drag) -> void:
	_drag = kind
	_start_rect = _rect_of(_selected)
	_start_others.clear()
	for id: String in _others:
		_start_others[id] = _rect_of(id)


func _follow(point: Vector2, free: bool) -> void:
	_pointer = point
	if point.distance_to(_pressed_at) > SLOP:
		_moved = true
	if _drag == Drag.LINK:
		_overlay.queue_redraw()
	elif _moved:
		var step: float = 1.0 if free else GRID
		var travel: Vector2 = (point - _pressed_at) / _page.scale
		if _drag == Drag.RESIZE:
			_place(_resized_rect(travel, step))
			return
		var moved: Rect2 = _moved_rect(travel, step)
		_place(moved)
		_place_others(moved.position - _start_rect.position)


func _release() -> void:
	var drag: Drag = _drag
	_drag = Drag.NONE
	_overlay.queue_redraw()
	if drag == Drag.LINK:
		var target: String = _node_at(_pointer)
		if target.is_empty() or target != _selected and StudioKit.can_focus(_node(target)):
			linked.emit(_selected, _direction, target)
	elif drag != Drag.NONE and _moved:
		var rects: Dictionary[String, Array] = {}
		for id: String in [_selected] + _others:
			var rect: Rect2 = _rect_of(id)
			rects[id] = [
				roundi(rect.position.x), roundi(rect.position.y),
				roundi(rect.size.x), roundi(rect.size.y),
			]
		placed.emit(rects)
	elif drag == Drag.MOVE and not _others.is_empty():
		picked.emit(_node_at(_pressed_at))


func _place_others(travel: Vector2) -> void:
	for id: String in _start_others:
		var start: Rect2 = _start_others[id]
		_place(Rect2(start.position + travel, start.size), id)


func _place(rect: Rect2, id: String = _selected) -> void:
	var view: MediaNodeView = _views[id]
	view.position = rect.position
	view.size = rect.size
	view.queue_redraw()
	_overlay.queue_redraw()


func _moved_rect(travel: Vector2, step: float) -> Rect2:
	# The whole selection stays on the page.
	var all: Rect2 = _start_rect
	for rect: Rect2 in _start_others.values():
		all = all.merge(rect)
	var corner: Vector2 = (_start_rect.position + travel).snappedf(step)
	var before: Vector2 = _start_rect.position - all.position
	corner = corner.clamp(before, StudioKit.PAGE - all.size + before)
	return Rect2(corner, _start_rect.size)


func _resized_rect(travel: Vector2, step: float) -> Rect2:
	var low: Vector2 = _start_rect.position
	var high: Vector2 = _start_rect.end
	for axis: int in [Vector2.AXIS_X, Vector2.AXIS_Y]:
		if _edges[axis] < 0.0:
			low[axis] = clampf(
				snappedf(low[axis] + travel[axis], step), 0.0, high[axis] - SMALLEST
			)
		elif _edges[axis] > 0.0:
			high[axis] = clampf(
				snappedf(high[axis] + travel[axis], step),
				low[axis] + SMALLEST,
				StudioKit.PAGE[axis]
			)
	return Rect2(low, high - low)


func _can_drop_data(_at: Vector2, data: Variant) -> bool:
	return data is Dictionary and data.has("studio_kind")


func _drop_data(at: Vector2, data: Variant) -> void:
	var kind: String = data["studio_kind"]
	added.emit(kind, ((at - _page.position) / _page.scale).snappedf(GRID))


## The front-most control under a point.
func _node_at(point: Vector2) -> String:
	for index: int in range(_nodes.size() - 1, -1, -1):
		var node: Dictionary = _nodes[index]
		if _on_screen(_rect_of(str(node["id"]))).has_point(point):
			return node["id"]
	return ""


func _node(id: String) -> Dictionary:
	return StudioMerge.find(_nodes, id)


func _rect_of(id: String) -> Rect2:
	var view: MediaNodeView = _views[id]
	return Rect2(view.position, view.size)


func _on_screen(rect: Rect2) -> Rect2:
	return Rect2(to_screen(rect.position), rect.size * _page.scale)


static func _corners_and_sides() -> Array[Vector2]:
	var found: Array[Vector2] = []
	for x: float in [-1.0, 0.0, 1.0]:
		for y: float in [-1.0, 0.0, 1.0]:
			if x != 0.0 or y != 0.0:
				found.append(Vector2(x, y))
	return found


func _draw_overlay() -> void:
	_overlay.draw_rect(_on_screen(StudioKit.SAFE_AREA), GUIDE, false, 1.0)
	for id: String in _stranded:
		if _views.has(id):
			_overlay.draw_rect(_on_screen(_rect_of(id)).grow(2.0), PROBLEM, false, 2.0)
	if show_links:
		for node: Dictionary in _nodes:
			_draw_links(node)
	if _views.has(_initial):
		var corner: Vector2 = _on_screen(_rect_of(_initial)).position
		_overlay.draw_circle(corner, 9.0, SELECTION)
		_overlay.draw_string(ThemeDB.fallback_font, corner + Vector2(-4.0, 5.0), "1",
			HORIZONTAL_ALIGNMENT_LEFT, -1, 14, Color.BLACK)
	for id: String in _others:
		_overlay.draw_rect(_on_screen(_rect_of(id)), SELECTION, false, 2.0)
	if _views.has(_selected):
		_draw_selection()


func _draw_links(node: Dictionary) -> void:
	var nav: Dictionary = node.get("nav", {})
	var from: Rect2 = _on_screen(_rect_of(str(node["id"])))
	for direction: String in nav:
		var target: String = nav[direction]
		if not _views.has(target):
			continue
		var arrow: Vector2 = ARROWS[direction]
		var start: Vector2 = from.get_center() + arrow * from.size / 2.0
		var to: Rect2 = _on_screen(_rect_of(target))
		var end: Vector2 = start.clamp(to.position, to.end)
		var color: Color = LINK if node["id"] == _selected else FAINT_LINK
		_draw_arrow(start, end, color)


func _draw_arrow(start: Vector2, end: Vector2, color: Color) -> void:
	_overlay.draw_line(start, end, color, 2.0, true)
	var back: Vector2 = (start - end).normalized() * 10.0
	if back == Vector2.ZERO:
		_overlay.draw_circle(end, 4.0, color)
		return
	var head: PackedVector2Array = [end, end + back.rotated(0.45), end + back.rotated(-0.45)]
	_overlay.draw_colored_polygon(head, color)


func _draw_selection() -> void:
	_overlay.draw_rect(_on_screen(_rect_of(_selected)), SELECTION, false, 2.0)
	if not _others.is_empty():
		return
	for edges: Vector2 in _corners_and_sides():
		var box: Rect2 = Rect2(resize_handle(edges), Vector2.ZERO).grow(HANDLE)
		_overlay.draw_rect(box, Color.WHITE)
		_overlay.draw_rect(box, SELECTION, false, 1.0)
	if not StudioKit.can_focus(_node(_selected)):
		return
	for direction: String in ARROWS:
		var center: Vector2 = link_nub(direction)
		var arrow: Vector2 = ARROWS[direction] * NUB
		var side: Vector2 = arrow.orthogonal()
		_overlay.draw_circle(center, NUB + 3.0, Color(0.0, 0.0, 0.0, 0.7))
		var points: PackedVector2Array = [
			center + arrow, center - arrow * 0.5 + side * 0.8, center - arrow * 0.5 - side * 0.8
		]
		_overlay.draw_colored_polygon(points, LINK)
	if _drag == Drag.LINK:
		_draw_arrow(link_nub(_direction), _pointer, LINK)
		var target: String = _node_at(_pointer)
		if not target.is_empty() and target != _selected and StudioKit.can_focus(_node(target)):
			_overlay.draw_rect(_on_screen(_rect_of(target)), LINK, false, 3.0)
