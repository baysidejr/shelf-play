@tool
class_name MediaCollectionView
extends MediaNodeView
## Shelves, grids, lists and galleries. Draws only the rows that can be seen.

const DEFAULT_GAP: int = 24
const PADDING: float = 20.0
const FILTER_HEIGHT: float = 64.0
const MAX_BADGES: int = 2
const BADGE: float = 32.0
const MARGIN: float = 80.0
const MOST_TITLE: float = 1100.0
const TITLE_GAP: float = 28.0
const SUBTITLE_SIZE: int = 22
const BADGE_SIZE: int = 20
## The shape of a capsule, and of the open one in a row.
const CAPSULE: float = 2.0 / 3.0
const OPEN_CAPSULE: float = 16.0 / 9.0
## Cells wider than this have room for text beside a tall cover.
const WIDE: float = 1.3
const COVER_MARGIN: float = 14.0
const EMPTY_TEXT: Dictionary[String, String] = {
	"library.games": "No games match this filter",
	"library.played": "No games yet",
	"library.movies": "No movies yet",
	"event.artifacts": "No pictures or recordings",
}

var _items: MediaItems = MediaItems.new()
## How far the rows are up, or the items of a single row are to the left.
var _scroll: float = 0.0:
	set(value):
		_scroll = value
		queue_redraw()
## Which item of a row of capsules is open. Between two items, both are partly open.
var _open: float = 0.0
## Where a single row is going.
var _goal: float = -1.0
var _opening: int = -1
var _slide: Tween


func spoken_name() -> String:
	if navigator.in_filters and is_focused():
		return "Filter, %s" % MediaLibraryView.FILTERS[navigator.focused_key()]
	var key: String = navigator.key_of(str(data["id"]))
	var items: MediaItems = navigator.items_of(str(data["id"]))
	if items.is_empty():
		return _empty_text()
	var item: Dictionary = items.at(items.find(key))
	return ("%s, %s" % [item["title"], item.get("subtitle", "")]).trim_suffix(", ")


func refresh() -> void:
	_items = navigator.items_of(str(data["id"]))
	if _is_row():
		_slide_to_current()
	else:
		_keep_focused_row_visible()
	super()


func advance(seconds: float) -> void:
	super(seconds)
	if _slide != null and _slide.is_valid():
		_slide.custom_step(seconds)


func _draw() -> void:
	if data.get("filterHeader", false):
		_draw_filters()
	var area: Rect2 = _area()
	if _items.is_empty():
		style.surface(self, area, Color(panel(style.card), 0.5 if data["kind"] == "gallery" else 1.0),
			radius())
		style.text(self, area.grow(-PADDING), _empty_text(), font_size(28), style.bold, style.ink,
			HORIZONTAL_ALIGNMENT_CENTER, true)
		if _is_item_focused():
			style.ring(self, area, radius())
		return
	var key: String = navigator.key_of(str(data["id"]))
	var focused: int = -1
	for index: int in range(_first_visible(), mini(_items.size(), _last_visible() + 1)):
		if _is_row() and not _is_on_page(_rect_of(index)):
			continue
		var is_current: bool = _items.key(index) == key
		if is_current and _is_item_focused():
			# It covers its neighbors while it grows, so it comes last.
			focused = index
		else:
			_draw_cell(_rect_of(index), _items.at(index), is_current)
	if focused >= 0:
		var rect: Rect2 = lifted(_rect_of(focused))
		_draw_cell(rect, _items.at(focused), true)
		style.ring(self, rect, radius())
		if _is_row() and data.get("titles", "inside") != "inside":
			_draw_title_beside(rect, str(_items.at(focused)["title"]))


func _rect_of(index: int) -> Rect2:
	var cell: Vector2 = _cell_size()
	if _is_row():
		return _in_row(index, _open, _scroll)
	@warning_ignore("integer_division")
	var at: Vector2 = Vector2(index % _columns(), index / _columns()) * (cell + Vector2(_gap(), _gap()))
	return Rect2(_area().position + at - Vector2(0.0, _scroll), cell)


func _in_row(index: int, open: float, scroll: float) -> Rect2:
	var cell: Vector2 = _cell_size()
	var rect: Rect2 = Rect2(Vector2(index * (cell.x + _gap()) - scroll, 0.0), cell)
	if data.get("preset") == "capsules":
		var extra: float = cell.y * OPEN_CAPSULE - cell.x
		rect.size.x += extra * maxf(0.0, 1.0 - absf(index - open))
		# What the items before this one take in addition.
		rect.position.x += extra * clampf(index - open, 0.0, 1.0)
	return rect


func _is_on_page(rect: Rect2) -> bool:
	return rect.end.x + position.x > 0.0 and rect.position.x + position.x < get_parent_area_size().x


func _draw_cell(rect: Rect2, item: Dictionary, is_current: bool) -> void:
	if is_current and _is_item_focused():
		style.shadow(self, rect, radius(), focus_amount)
	if data.get("preset") in ["tiles", "capsules"]:
		_draw_tile(rect, item, is_current)
	elif _shows_works() or not str(item.get("art", "")).is_empty():
		_draw_work(rect, item, is_current)
	else:
		_draw_note(rect, item, is_current)


## Centered above its item or at the left below it, but never past an edge of the page.
func _draw_title_beside(rect: Rect2, title: String) -> void:
	var text_size: int = font_size(34)
	var width: float = minf(MOST_TITLE, style.bold.get_string_size(
		title, HORIZONTAL_ALIGNMENT_LEFT, -1, text_size).x + 4.0)
	var height: float = style.bold.get_height(text_size)
	var left: float = MARGIN - position.x
	var is_above: bool = data["titles"] == "above"
	var x: float = clampf(rect.get_center().x - width / 2.0 if is_above else rect.position.x, left,
		left + get_parent_area_size().x - 2.0 * MARGIN - width)
	var y: float = -TITLE_GAP - height if is_above else size.y + TITLE_GAP
	style.text(self, Rect2(x, y, width, height + 1.0), title, text_size, style.bold,
		style.link if is_above else style.ink)


## Only the picture. In a grid, the title of the item in focus stands on it.
func _draw_tile(rect: Rect2, item: Dictionary, is_current: bool) -> void:
	style.panel(self, rect, style.raised_card if is_current else style.card, radius())
	var extent: Vector2 = _cell_size()
	if _is_row() and data.get("preset") == "capsules":
		# One picture for both shapes, so that nothing has to load while it opens.
		extent.x = extent.y * OPEN_CAPSULE
	var art: Texture2D = picture(MediaArtCache.LIBRARY, str(item.get("art", "")), extent, true)
	var says_title: bool = art == null or (is_current and _is_item_focused() and not _is_row())
	if art != null:
		style.cover(self, rect, art, radius())
	if not says_title:
		return
	var inner: Rect2 = rect.grow(-16.0)
	var text_size: int = font_size(22)
	var line: float = style.bold.get_height(text_size)
	var title: TextParagraph = MediaThemeStyle.paragraph(
		str(item["title"]), inner.size.x, text_size, style.bold, HORIZONTAL_ALIGNMENT_LEFT)
	var height: float = line * mini(title.get_line_count(), 2)
	var top: float = inner.end.y - height
	if art != null:
		style.shade(self, rect, top, radius())
	else:
		_draw_placeholder(rect, top)
	style.text(self, Rect2(inner.position.x, top, inner.size.x, height + 1.0), str(item["title"]),
		text_size, style.bold, style.inks(art != null)[0])


## A title with its picture. The text stands at the bottom.
func _draw_work(rect: Rect2, item: Dictionary, is_current: bool) -> void:
	var color: Color = panel(style.raised_card if is_current else style.card)
	style.panel(self, rect, color, radius())
	var inner: Rect2 = rect.grow_individual(-PADDING, -PADDING, -PADDING, -16.0)
	var is_beside: bool = false
	# Not the size while it grows, which would load a new picture for each step.
	var art: Texture2D = picture(MediaArtCache.LIBRARY, str(item.get("art", "")), _cell_size(), true)
	if art != null and rect.size.aspect() > WIDE and art.get_size().aspect() <= 1.0:
		# A tall cover takes the left side of a wide cell, and the text stands beside it.
		is_beside = true
		var taken: float = rect.size.y * art.get_size().aspect()
		inner = inner.grow_individual(-taken, 0.0, 0.0, 0.0)
	var badges: Array = item.get("badges", [])
	var subtitle: String = item.get("subtitle", "")
	var title_size: int = font_size(26 if rect.size.x > 320.0 else 22)
	var y: float = inner.end.y
	var badge_top: float = y - BADGE
	if not badges.is_empty():
		y = badge_top - 8.0
	var subtitle_height: float = style.regular.get_height(SUBTITLE_SIZE)
	if not subtitle.is_empty():
		y -= subtitle_height
	var subtitle_top: float = y
	# Without a picture there is room for all of a long title.
	var title: TextParagraph = MediaThemeStyle.paragraph(
		str(item["title"]), inner.size.x, title_size, style.bold, HORIZONTAL_ALIGNMENT_LEFT)
	var line: float = style.bold.get_height(title_size)
	var lines: int = clampi(floori((y - inner.position.y) / line), 1,
		1 if art != null and not is_beside else 3)
	var title_height: float = line * mini(title.get_line_count(), lines)
	var top: float = y - title_height
	var inks: Array[Color] = style.inks(art != null)
	if art != null:
		_draw_cover(rect, art, top, is_beside)
	else:
		_draw_placeholder(rect, top)
	style.text(self, Rect2(inner.position.x, top, inner.size.x, title_height + 1.0),
		str(item["title"]), title_size, style.bold, inks[0])
	if not subtitle.is_empty():
		style.text(self, Rect2(inner.position.x, subtitle_top, inner.size.x, subtitle_height + 1.0),
			subtitle, SUBTITLE_SIZE, style.regular, inks[1])
	if not badges.is_empty():
		_draw_badges(Rect2(inner.position.x, badge_top, inner.size.x, BADGE), badges)


## All of a cover, and never under the text: at the left of a wide cell, or above the text. Only a picture
## with the shape of its cell fills it, and the text stands on its lower part.
func _draw_cover(rect: Rect2, art: Texture2D, top: float, is_beside: bool) -> void:
	if is_beside:
		style.cover(self, rect, art, radius(), 1.0, rect, Vector2(0.0, 0.5))
	elif MediaThemeStyle.has_shape(art, rect.size):
		style.picture(self, rect, art, radius())
		style.shade(self, rect, top, radius())
	else:
		var above: Rect2 = rect.grow(-COVER_MARGIN)
		above.end.y = top - COVER_MARGIN
		style.cover(self, rect, art, radius(), 1.0, above)


## Something to read, such as an event of a story: the date, the title and what happened.
func _draw_note(rect: Rect2, item: Dictionary, is_current: bool) -> void:
	style.panel(self, rect,
		panel(style.raised_card if is_current else style.card), radius())
	var inner: Rect2 = rect.grow_individual(-PADDING, -16.0, -PADDING, -16.0)
	var subtitle: String = item.get("subtitle", "")
	if not subtitle.is_empty():
		var used: float = style.text(self, Rect2(inner.position, Vector2(inner.size.x,
			style.regular.get_height(SUBTITLE_SIZE) + 1.0)), subtitle, SUBTITLE_SIZE, style.regular,
			style.muted)
		inner = inner.grow_individual(0.0, -used - 6.0, 0.0, 0.0)
	var title_size: int = font_size(26)
	var line: float = style.bold.get_height(title_size)
	var used: float = style.text(self, Rect2(inner.position, Vector2(inner.size.x,
		clampf(inner.size.y, line, line * 3.0) + 1.0)), str(item["title"]), title_size, style.bold)
	inner = inner.grow_individual(0.0, -used - 8.0, 0.0, 0.0)
	var summary: String = item.get("summary", "")
	var summary_size: int = font_size(22)
	if not summary.is_empty() and inner.size.y >= style.regular.get_height(summary_size):
		style.text(self, inner, summary, summary_size, style.regular, style.muted)


## Stands in for a picture that is missing or on its way.
func _draw_placeholder(rect: Rect2, below: float) -> void:
	var room: float = below - rect.position.y
	if room < 72.0:
		return
	var glyph: String = "movies" if data["bind"] == "library.movies" else "games"
	MediaGlyphs.paint(self, glyph, Vector2(rect.get_center().x, rect.position.y + room / 2.0),
		minf(44.0, room * 0.28), Color(style.ink, 0.22))


func _shows_works() -> bool:
	return str(data["bind"]).begins_with("library.")


func _draw_badges(rect: Rect2, badges: Array) -> void:
	var shown: Array = badges.slice(0, MAX_BADGES)
	if badges.size() > MAX_BADGES:
		shown.append("+%d" % (badges.size() - MAX_BADGES))
	var x: float = rect.position.x
	for badge: String in shown:
		var width: float = style.regular.get_string_size(
			badge, HORIZONTAL_ALIGNMENT_LEFT, -1, BADGE_SIZE).x + 24.0
		var pill: Rect2 = Rect2(x, rect.position.y, width, rect.size.y)
		style.surface(self, pill, Color(style.background, 0.8), int(BADGE / 2.0))
		style.text(self, pill, badge, BADGE_SIZE, style.regular, style.ink,
			HORIZONTAL_ALIGNMENT_CENTER, true)
		x += width + 8.0


func _draw_filters() -> void:
	var chosen: String = navigator.filter_of(str(data["id"]))
	var x: float = 0.0
	for filter: String in MediaLibraryView.FILTERS:
		var label: String = MediaLibraryView.FILTERS[filter]
		var width: float = style.bold.get_string_size(
			label, HORIZONTAL_ALIGNMENT_LEFT, -1, 24).x + 48.0
		var rect: Rect2 = Rect2(x, 0.0, width, FILTER_HEIGHT - 12.0)
		var is_chosen: bool = filter == chosen
		style.surface(self, rect,
			style.strong if is_chosen else style.card, 26)
		style.text(self, rect, label, 24, style.bold, style.on_strong if is_chosen else style.ink,
			HORIZONTAL_ALIGNMENT_CENTER, true)
		if is_chosen and navigator.in_filters and is_focused():
			style.ring(self, rect, 26)
		x += width + 16.0


func _empty_text() -> String:
	if navigator.library.is_empty():
		return "Add sources"
	return EMPTY_TEXT.get(str(data["bind"]), "No history yet")


func _is_item_focused() -> bool:
	return is_focused() and not navigator.in_filters


func _is_row() -> bool:
	return data.get("flow", "grid") == "row"


## Slides a single row until the current item is all there. It never slides when a screen opens.
func _slide_to_current() -> void:
	var index: int = maxi(0, _items.find(navigator.key_of(str(data["id"]))))
	var rect: Rect2 = _in_row(index, index, 0.0)
	var goal: float = clampf(maxf(_goal, 0.0), rect.end.x - size.x, rect.position.x)
	if goal == _goal and index == _opening:
		return
	var is_first: bool = _goal < 0.0
	_goal = goal
	_opening = index
	if _slide != null:
		_slide.kill()
	if is_first or style.focus_seconds <= 0.0 or not is_inside_tree():
		_open = index
		_scroll = goal
		return
	_slide = create_tween().set_parallel().set_trans(style.transition).set_ease(style.easing)
	_slide.tween_property(self, "_open", float(index), style.focus_seconds * 1.5)
	_slide.tween_property(self, "_scroll", goal, style.focus_seconds * 1.5)


func _keep_focused_row_visible() -> void:
	var key: String = navigator.key_of(str(data["id"]))
	var index: int = _items.find(key)
	@warning_ignore("integer_division")
	var row: int = maxi(0, index) / _columns()
	var top: float = row * (_cell_size().y + _gap())
	var bottom: float = top + _cell_size().y
	_scroll = clampf(_scroll, bottom - _area().size.y, top)


## A single row runs on to both edges of the page.
func _first_visible() -> int:
	if _is_row():
		return 0
	return maxi(0, ceili(_scroll / (_cell_size().y + _gap()))) * _columns()


func _last_visible() -> int:
	if _is_row():
		return _items.size() - 1
	var rows: int = floori((_area().size.y + _gap()) / (_cell_size().y + _gap()))
	return _first_visible() + maxi(1, rows) * _columns() - 1


func _area() -> Rect2:
	var top: float = FILTER_HEIGHT + 12.0 if data.get("filterHeader", false) else 0.0
	return Rect2(0.0, top, size.x, size.y - top)


func _cell_size() -> Vector2:
	var width: float = (size.x - _gap() * (_columns() - 1)) / _columns()
	var height: float = _area().size.y
	match data.get("preset"):
		"tiles":
			return Vector2(height, height) if _is_row() else Vector2(width, width)
		"capsules":
			return Vector2(height * CAPSULE, height) if _is_row() \
				else Vector2(width, width / CAPSULE)
		"poster":
			height = minf(height, (height - _gap()) / 2.0)
		"text-list":
			height = minf(height, 128.0)
	return Vector2(width, height)


func _columns() -> int:
	return data.get("columns", maxi(1, _items.size()))


func _gap() -> int:
	return data.get("gap", DEFAULT_GAP)
