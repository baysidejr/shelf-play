@tool
class_name MediaTimelineView
extends MediaNodeView
## A game's history as one line that the viewer travels along. The current event stands on the line and is
## told above it. Left and Right go to the next event, Up and Down to another chapter.
##
## It paints the whole page behind itself, so it goes first on its screen.

const PAGE: Vector2 = Vector2(1920.0, 1080.0)
const PADDING: float = 32.0
const STRIPE: float = 6.0
## How much of a picture still shows behind text.
const VEIL: Color = Color(0.0, 0.0, 0.0, 0.7)
const PALE_VEIL: float = 0.82
## The scene behind the page is a little wider than the page, and moves as the viewer travels.
const SCENE: float = 1.1
const TITLE_WIDTH: float = 660.0
const DOT: float = 6.0
const STOP: float = 20.0
const CURSOR: float = 38.0
const ARROW: float = 18.0
const YEAR_WIDTH: float = 110.0
const PICTURE_WIDTH: float = 560.0
const CREDIT_GAP: float = 6.0
const THUMB: Vector2 = Vector2(150.0, 84.0)
## A pause at least this long is worth a word.
const PAUSE: int = 2
## Each chapter has a color of its own, this far from the last one around the color wheel.
const HUE_STEP: float = 0.14
const TRAVEL: float = 2.5
const GLYPHS: Dictionary[String, String] = {
	"development": "settings", "announcement": "movies", "trailer": "movies", "release": "disc",
	"platform_release": "games", "drm_free_milestone": "games", "remaster": "disc",
	"expansion": "cartridge", "patch": "settings",
}

var _stops: Array[Dictionary] = []
var _colors: Array[Color] = []
## Where the viewer is on the line. Between two events while it moves.
var _at: float = 0.0:
	set(value):
		_at = value
		queue_redraw()
var _goal: int = -1
var _travel: Tween


func spoken_name() -> String:
	var stop: Dictionary = _current()
	if stop.is_empty():
		return "No history yet"
	var event: Dictionary = stop["event"]
	return "%s, %s, %s. %s" % [
		stop["chapterTitle"], event["displayDate"], event["title"], event["summary"]]


func refresh() -> void:
	_stops = navigator.library.stops(navigator.work)
	_colors.clear()
	if not _stops.is_empty():
		for chapter: int in int(_stops[-1]["chapter"]) + 1:
			_colors.append(_chapter_color(chapter))
	var index: int = _index()
	if index != _goal:
		var is_first: bool = _goal < 0
		_goal = index
		if _travel != null:
			_travel.kill()
		if is_first or style.focus_seconds <= 0.0 or not is_inside_tree():
			_at = index
		else:
			_travel = create_tween().set_trans(style.transition).set_ease(style.easing)
			_travel.tween_property(self, "_at", float(index), style.focus_seconds * TRAVEL)
	super()


func advance(seconds: float) -> void:
	super(seconds)
	if _travel != null and _travel.is_valid():
		_travel.custom_step(seconds)


## It is behind everything else on the page, even with the focus.
func _put_in_order() -> void:
	RenderingServer.canvas_item_set_draw_index(get_canvas_item(), get_index())


func _index() -> int:
	return maxi(0, _stops.find_custom(func(stop: Dictionary) -> bool:
		return stop["event"]["id"] == navigator.event))


func _current() -> Dictionary:
	return {} if _stops.is_empty() else _stops[_index()]


func _draw() -> void:
	_draw_scene()
	if _stops.is_empty():
		_veil(_page())
		var room: Rect2 = Rect2(Vector2.ZERO, size)
		style.panel(self, room, panel(style.card), radius())
		style.text(self, room.grow(-PADDING), "No history yet", font_size(34), style.bold, style.ink,
			HORIZONTAL_ALIGNMENT_CENTER, true)
		style.ring(self, room, radius())
		return
	var top: float = _draw_heading()
	top = _draw_overview(top)
	var line: float = size.y - _label_height() - CURSOR - 12.0
	_draw_event(Rect2(0.0, top, size.x, line - CURSOR - THUMB.y - 28.0 - top), line)
	_draw_line(line)


## The whole page, in the coordinates of this control.
func _page() -> Rect2:
	return Rect2(-position, PAGE)


func _across(top: float, bottom: float) -> Rect2:
	return Rect2(-position.x, top, PAGE.x, bottom - top)


func _veil(rect: Rect2) -> void:
	draw_rect(rect, Color(style.background, PALE_VEIL) if style.is_light else VEIL)


func _draw_scene() -> void:
	var page: Rect2 = _page()
	var wide: Vector2 = Vector2(page.size.x * SCENE, page.size.y)
	var art: Texture2D = picture(
		MediaArtCache.LIBRARY, navigator.library.backdrop_of(navigator.work), wide)
	if art == null:
		return
	if art.has_meta(MediaArtCache.SOFT):
		# Box art is never cut up for a scene. Its colors are enough.
		draw_texture_rect(art.get_meta(MediaArtCache.SOFT), page, false)
		return
	var way: float = _at / maxf(1.0, _stops.size() - 1.0)
	# Only the part on the page, because the control doesn't clip.
	var shown: Vector2 = art.get_size() * page.size / wide
	draw_texture_rect_region(
		art, page, Rect2(Vector2((art.get_size().x - shown.x) * way, 0.0), shown))


## The chapter on a band of its own color. Returns where the band ends.
func _draw_heading() -> float:
	var stop: Dictionary = _current()
	var small: int = font_size(24)
	var large: int = font_size(48)
	var small_height: float = style.bold.get_height(small)
	var large_height: float = style.bold.get_height(large)
	var bottom: float = small_height + large_height + 4.0
	var color: Color = _color_at(_at)
	draw_rect(_across(-position.y, bottom), color)
	draw_rect(_across(bottom, bottom + STRIPE), color.lightened(0.35))
	var width: float = size.x - TITLE_WIDTH - PADDING
	style.text(self, Rect2(0.0, -8.0, width, small_height + 1.0),
		"CHAPTER %d OF %d" % [int(stop["chapter"]) + 1, _colors.size()], small, style.bold,
		style.on_strong)
	style.text(self, Rect2(0.0, small_height - 10.0, width, large_height + 1.0),
		str(stop["chapterTitle"]), large, style.bold, style.on_strong)
	style.text(self, Rect2(size.x - TITLE_WIDTH, -8.0, TITLE_WIDTH, bottom),
		navigator.library.text("history.title", navigator.work, ""), font_size(26), style.regular,
		style.on_strong, HORIZONTAL_ALIGNMENT_RIGHT, true)
	return bottom + STRIPE


## Every event as a dot, with more room between chapters, and the year of the current one.
func _draw_overview(top: float) -> float:
	var text_size: int = font_size(22)
	var height: float = style.bold.get_height(text_size)
	var bottom: float = top + 44.0 + height + 8.0
	_veil(_across(top, bottom))
	var y: float = top + 26.0
	draw_line(Vector2(_dot_x(0.0), y), Vector2(_dot_x(_stops.size() - 1.0), y),
		Color(style.ink, 0.35), 3.0, true)
	for index: int in _stops.size():
		var is_past: bool = index <= roundi(_at)
		draw_circle(Vector2(_dot_x(index), y), DOT,
			_mark_color(index) if is_past else Color(style.ink, 0.5), true, -1.0, true)
	var here: Vector2 = Vector2(_dot_x(_at), y)
	draw_circle(here, DOT * 2.2, style.focus, true, -1.0, true)
	draw_circle(here, DOT * 1.3, _color_at(_at), true, -1.0, true)
	_draw_year(_current()["event"], here.x, top + 44.0, text_size, style.bold)
	for index: int in _stops.size():
		# Also where each chapter begins, and at the end, unless that is too close to the current one.
		var is_first: bool = index == 0 or _stops[index]["chapter"] != _stops[index - 1]["chapter"]
		var x: float = _dot_x(index)
		if (is_first or index == _stops.size() - 1) and absf(x - here.x) > YEAR_WIDTH * 0.75:
			_draw_year(_stops[index]["event"], x, top + 44.0, text_size, style.regular)
	return bottom


func _draw_year(event: Dictionary, x: float, top: float, text_size: int, font: Font) -> void:
	style.text(self, Rect2(x - YEAR_WIDTH / 2.0, top, YEAR_WIDTH, font.get_height(text_size) + 1.0),
		_year(event), text_size, font, style.ink, HORIZONTAL_ALIGNMENT_CENTER)


func _dot_x(index: float) -> float:
	var last: float = _stops.size() - 1.0
	if last <= 0.0:
		return size.x / 2.0
	var room: float = size.x - 80.0
	var chapters: float = _colors.size() - 1.0
	var step: float = room / (last + chapters)
	var low: int = clampi(floori(index), 0, _stops.size() - 1)
	var high: int = mini(low + 1, _stops.size() - 1)
	var from: float = low + float(_stops[low]["chapter"])
	var to: float = high + float(_stops[high]["chapter"])
	return 40.0 + step * lerpf(from, to, index - low)


## What happened, beside its picture or its date in large figures.
func _draw_event(rect: Rect2, line: float) -> void:
	var event: Dictionary = _current()["event"]
	var shown: float = 1.0 - clampf(absf(_at - _goal) * 1.6, 0.0, 1.0)
	_veil(_across(rect.position.y, rect.end.y))
	var x: float = _stop_x(_at)
	draw_line(Vector2(x, rect.end.y), Vector2(x, line - CURSOR), style.ink, 4.0, true)
	var room: Rect2 = rect.grow_individual(0.0, -PADDING * 0.75, 0.0, -PADDING * 0.75)
	room.position.x += (_goal - _at) * 60.0
	var taken: float = _draw_picture_of(event, Rect2(room.position, Vector2(PICTURE_WIDTH, room.size.y)),
		shown)
	var has_picture: bool = taken > 0.0
	if not has_picture:
		taken = _draw_date(event, room, shown)
	room = room.grow_individual(-taken - 56.0, 0.0, 0.0, 0.0)
	var ink: Color = Color(style.ink, shown)
	if has_picture:
		room = _write(room, str(event["displayDate"]), font_size(26), style.bold, ink, 1, 2.0)
	room = _write(room, str(event["title"]), font_size(42), style.bold, ink, 2, 10.0)
	room = _write(room, str(event["summary"]), font_size(30), style.bold, ink, 3, 14.0)
	_write(room, str(event["body"]), font_size(28), style.regular, ink, 100, 0.0)


## Writes at the top of a rectangle and returns what is left of it.
func _write(room: Rect2, value: String, text_size: int, font: Font, color: Color, lines: int,
	gap: float
) -> Rect2:
	var line: float = font.get_height(text_size)
	if value.is_empty() or room.size.y < line:
		return room
	var used: float = style.text(self, Rect2(room.position,
		Vector2(room.size.x, minf(room.size.y, line * lines) + 1.0)), value, text_size, font, color)
	return room.grow_individual(0.0, -used - gap, 0.0, 0.0)


## Shows all of the event's picture with a word on whose it is, or the cover of the game that came out. Returns
## the width.
func _draw_picture_of(event: Dictionary, room: Rect2, alpha: float) -> float:
	var id: String = _picture_id(event)
	var found: Dictionary = navigator.library.found_picture(navigator.work, str(event["id"]))
	var is_found: bool = not found.is_empty() and found["assetId"] == id
	var credit: String = found["credit"] if is_found else ""
	var small: int = font_size(20)
	var line: float = 0.0 if credit.is_empty() else style.regular.get_height(small)
	if line > 0.0:
		room.size.y -= line + CREDIT_GAP
	var art: Texture2D = picture(MediaArtCache.LIBRARY, id, room.size.max(Vector2.ONE), true)
	if art == null:
		return 0.0
	var whole: Vector2 = art.get_size()
	whole *= minf(room.size.x / whole.x, room.size.y / whole.y)
	var place: Rect2 = Rect2(room.position, whole)
	style.shadow(self, place, radius(), alpha)
	style.picture(self, place, art, radius(), alpha)
	if credit.is_empty():
		return whole.x
	var width: float = style.regular.get_string_size(credit, HORIZONTAL_ALIGNMENT_LEFT, -1, small).x + 2.0
	width = clampf(width, whole.x, PICTURE_WIDTH)
	style.text(self, Rect2(place.position.x, place.end.y + CREDIT_GAP, width, line + 1.0), credit, small,
		style.regular, Color(style.ink, alpha))
	return width


func _picture_id(event: Dictionary) -> String:
	for artifact: Dictionary in event["artifacts"]:
		if artifact["kind"] in ["image", "page"]:
			return artifact["assetId"]
	var found: Dictionary = navigator.library.found_picture(navigator.work, str(event["id"]))
	if not found.is_empty():
		return found["assetId"]
	var game: String = event.get("playWorkId", "")
	if game.is_empty() and event["category"] == "release":
		game = navigator.work
	return navigator.library.art_of(game)


## The year in large figures, with the day and month above it. Returns the width.
func _draw_date(event: Dictionary, room: Rect2, alpha: float) -> float:
	var ink: Color = Color(style.ink, alpha)
	var width: float = PICTURE_WIDTH * 0.72
	var year: String = _year(event)
	var date: String = event["displayDate"]
	if year.is_empty() or not date.contains(year):
		style.text(self, Rect2(room.position, Vector2(width, room.size.y)), date, font_size(48),
			style.bold, ink, HORIZONTAL_ALIGNMENT_CENTER, true)
		return width
	var rest: String = date.replace(year, "").strip_edges().trim_suffix(",")
	var large: int = font_size(150)
	# Large figures stay inside their column with every text size.
	while style.bold.get_string_size(year, HORIZONTAL_ALIGNMENT_LEFT, -1, large).x > width:
		large -= 4
	var small: int = font_size(36)
	var large_height: float = style.bold.get_height(large)
	var small_height: float = 0.0 if rest.is_empty() else style.bold.get_height(small)
	var top: float = room.position.y + maxf(0.0, (room.size.y - large_height - small_height) / 2.0)
	if not rest.is_empty():
		style.text(self, Rect2(room.position.x, top, width, small_height + 1.0), rest, small,
			style.bold, ink, HORIZONTAL_ALIGNMENT_CENTER)
	style.text(self, Rect2(room.position.x, top + small_height, width, large_height + 1.0), year,
		large, style.bold, ink, HORIZONTAL_ALIGNMENT_CENTER)
	return width


func _spacing() -> float:
	return size.x / float(data.get("columns", 4))


## The current event always stands in the same place, one step from the left. The line moves.
func _stop_x(index: float) -> float:
	return 40.0 + _spacing() * (1.0 + index - _at)


func _label_height() -> float:
	return style.regular.get_height(font_size(22)) + 2.0 * style.bold.get_height(font_size(24)) + 4.0


func _draw_line(y: float) -> void:
	_veil(_across(y + STOP + 6.0, PAGE.y - position.y))
	for index: int in _stops.size() - 1:
		var from: float = maxf(_stop_x(index), -position.x)
		var to: float = minf(_stop_x(index + 1), PAGE.x - position.x)
		if to > from:
			# A dark edge keeps the line visible over any picture.
			draw_line(Vector2(from, y), Vector2(to, y), Color(style.background, 0.8), 14.0)
			draw_line(Vector2(from, y), Vector2(to, y), _mark_color(index), 6.0)
			_draw_pause(index, y)
	for index: int in _stops.size():
		var x: float = _stop_x(index)
		if x > -position.x - _spacing() and x < PAGE.x - position.x + STOP:
			_draw_stop(index, Vector2(x, y))
	_draw_cursor(y)


func _draw_stop(index: int, center: Vector2) -> void:
	var event: Dictionary = _stops[index]["event"]
	# 1 for the event under the cursor, which is told above.
	var near: float = 1.0 - clampf(absf(index - _at), 0.0, 1.0)
	draw_circle(center, STOP + 5.0, style.background, true, -1.0, true)
	draw_circle(center, STOP, _chapter_of(index), true, -1.0, true)
	draw_circle(center, STOP, style.ink, false, 3.0, true)
	MediaGlyphs.paint(self, _glyph(event), center, STOP * 0.5, style.on_strong)
	var art: Texture2D = null
	var has_one: bool = (not event["artifacts"].is_empty()
		or not navigator.library.found_picture(navigator.work, str(event["id"])).is_empty())
	if near < 1.0 and has_one:
		art = picture(MediaArtCache.LIBRARY, _picture_id(event), THUMB, true)
	if art != null:
		var whole: Vector2 = art.get_size()
		whole *= minf(THUMB.x / whole.x, THUMB.y / whole.y)
		style.picture(self, Rect2(center - Vector2(whole.x / 2.0, STOP + 10.0 + whole.y), whole), art,
			mini(radius(), 8), 1.0 - near)
	var width: float = _spacing() - 40.0
	var left: float = center.x - STOP
	# Only whole labels, because half a word at the edge says nothing.
	if left < -position.x or left + width > PAGE.x - position.x:
		return
	var date_size: int = font_size(22)
	var top: float = center.y + CURSOR + 10.0
	var used: float = style.text(self, Rect2(left, top, width, style.regular.get_height(date_size) + 1.0),
		str(event["displayDate"]), date_size, style.regular, style.ink)
	var title_size: int = font_size(24)
	style.text(self, Rect2(left, top + used + 2.0, width, 2.0 * style.bold.get_height(title_size) + 1.0),
		str(event["title"]), title_size, style.bold, style.ink)


## Says so when years went by between two events.
func _draw_pause(index: int, y: float) -> void:
	var from: String = _year(_stops[index]["event"])
	var to: String = _year(_stops[index + 1]["event"])
	if from.is_empty() or to.is_empty() or int(to) - int(from) < PAUSE:
		return
	var value: String = "%d years later" % (int(to) - int(from))
	var text_size: int = font_size(20)
	var extent: Vector2 = Vector2(style.regular.get_string_size(
		value, HORIZONTAL_ALIGNMENT_LEFT, -1, text_size).x + 28.0, style.regular.get_height(text_size) + 8.0)
	var pill: Rect2 = Rect2(
		Vector2((_stop_x(index) + _stop_x(index + 1)) / 2.0, y) - extent / 2.0, extent)
	if pill.position.x < -position.x or pill.end.x > PAGE.x - position.x:
		return
	style.surface(self, pill, style.background, int(extent.y / 2.0))
	style.text(self, pill, value, text_size, style.regular, style.ink, HORIZONTAL_ALIGNMENT_CENTER, true)


func _draw_cursor(y: float) -> void:
	var center: Vector2 = Vector2(_stop_x(_at), y)
	draw_circle(center, CURSOR + 3.0, Color.BLACK, true, -1.0, true)
	draw_circle(center, CURSOR, style.focus, true, -1.0, true)
	draw_circle(center, CURSOR - 6.0, _color_at(_at), true, -1.0, true)
	MediaGlyphs.paint(self, _glyph(_current()["event"]), center, CURSOR * 0.45, style.on_strong)
	for side: int in [-1, 1]:
		if _goal + side >= 0 and _goal + side < _stops.size():
			var tip: Vector2 = center + Vector2(side * (CURSOR + 14.0 + ARROW * 1.4), 0.0)
			var back: Vector2 = tip - Vector2(side * ARROW * 1.4, 0.0)
			var points: PackedVector2Array = [
				tip, back + Vector2(0.0, ARROW), back - Vector2(0.0, ARROW)]
			draw_colored_polygon(points, style.focus)
			points.append(tip)
			draw_polyline(points, Color.BLACK, 3.0, true)


func _chapter_color(chapter: int) -> Color:
	var color: Color = style.accent
	color.h = fposmod(color.h + chapter * HUE_STEP, 1.0)
	return MediaThemeStyle.readable_panel(color, style.on_strong)


func _chapter_of(index: int) -> Color:
	return _colors[int(_stops[index]["chapter"])]


## A chapter's color for thin marks on the page, light or dark enough to be seen there.
func _mark_color(index: int) -> Color:
	return _chapter_of(index) if style.is_light else _chapter_of(index).lightened(0.35)


func _color_at(at: float) -> Color:
	var low: int = clampi(floori(at), 0, _stops.size() - 1)
	return _chapter_of(low).lerp(_chapter_of(mini(low + 1, _stops.size() - 1)), at - low)


static func _glyph(event: Dictionary) -> String:
	return GLYPHS.get(str(event["category"]), "history")


## Empty if nobody knows the date.
static func _year(event: Dictionary) -> String:
	return "" if event["date"] == null else str(event["date"]).get_slice("-", 0)
