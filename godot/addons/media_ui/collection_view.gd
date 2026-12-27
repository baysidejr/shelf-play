@tool
class_name MediaCollectionView
extends MediaNodeView
## Shelves, grids, lists and galleries. Draws only the rows that can be seen.

const DEFAULT_GAP: int = 24
const PADDING: float = 20.0
const FILTER_HEIGHT: float = 64.0
const MAX_BADGES: int = 2
const EMPTY_TEXT: Dictionary[String, String] = {
	"library.games": "No games match this filter",
	"library.movies": "No movies yet",
	"event.artifacts": "No pictures or recordings",
}

var _items: Array[Dictionary] = []
var _scroll: float = 0.0


func spoken_name() -> String:
	if navigator.in_filters and is_focused():
		return "Filter, %s" % MediaLibraryView.FILTERS[navigator.focused_key()]
	var key: String = navigator.key_of(str(data["id"]))
	for item: Dictionary in navigator.items_of(str(data["id"])):
		if item["key"] == key:
			return ("%s, %s" % [item["title"], item.get("subtitle", "")]).trim_suffix(", ")
	return _empty_text()


func refresh() -> void:
	_items = navigator.items_of(str(data["id"]))
	_keep_focused_row_visible()
	super()


func _draw() -> void:
	if data.get("filterHeader", false):
		_draw_filters()
	var area: Rect2 = _area()
	if _items.is_empty():
		style.surface(self, area, panel(style.card), radius())
		style.text(self, area.grow(-PADDING), _empty_text(), font_size(28), style.bold, style.TEXT,
			HORIZONTAL_ALIGNMENT_CENTER, true)
		if _is_item_focused():
			style.ring(self, area, radius())
		return
	var key: String = navigator.key_of(str(data["id"]))
	var cell: Vector2 = _cell_size()
	var columns: int = _columns()
	var focused: Rect2 = Rect2()
	for index: int in range(_first_visible(), mini(_items.size(), _last_visible() + 1)):
		@warning_ignore("integer_division")
		var row: int = index / columns
		var at: Vector2 = Vector2(index % columns, row) * (cell + Vector2(_gap(), _gap()))
		var rect: Rect2 = Rect2(area.position + at - Vector2(0.0, _scroll), cell)
		var is_current: bool = _items[index]["key"] == key
		if is_current and _is_item_focused():
			rect = lifted(rect)
			focused = rect
		_draw_cell(rect, _items[index], is_current)
	if focused.has_area():
		style.ring(self, focused, radius())


func _draw_cell(rect: Rect2, item: Dictionary, is_current: bool) -> void:
	style.surface(self, rect, panel(MediaThemeStyle.raised(style.card) if is_current else style.card),
		radius())
	var inner: Rect2 = rect.grow(-PADDING)
	var art: Texture2D = picture(MediaArtCache.LIBRARY, str(item.get("art", "")), rect.size)
	if art != null:
		inner = _draw_art(rect, art, item)
	var title_size: int = font_size(26 if rect.size.x > 320.0 else 22)
	var badges: Array = item.get("badges", [])
	var footer: float = 40.0 if not badges.is_empty() else 0.0
	var subtitle: String = item.get("subtitle", "")
	if not subtitle.is_empty():
		var line: Rect2 = Rect2(inner.position, Vector2(inner.size.x, 32.0))
		if not badges.is_empty():
			line.position.y = inner.end.y - footer - 36.0
		var used: float = style.text(self, line, subtitle, 20, style.regular, style.MUTED_TEXT)
		if badges.is_empty():
			inner = inner.grow_individual(0.0, -used - 6.0, 0.0, 0.0)
	style.text(self, inner.grow_individual(0.0, 0.0, 0.0, -footer), str(item["title"]), title_size,
		style.bold)
	if not badges.is_empty():
		_draw_badges(Rect2(inner.position.x, inner.end.y - 32.0, inner.size.x, 32.0), badges)


## Covers the cell and returns the darkened part that the text goes in.
func _draw_art(rect: Rect2, art: Texture2D, item: Dictionary) -> Rect2:
	style.picture(self, rect, art, radius())
	var text: float = style.bold.get_height(font_size(26 if rect.size.x > 320.0 else 22)) + 28.0
	if not item.get("badges", []).is_empty():
		text += 44.0
	if not str(item.get("subtitle", "")).is_empty():
		text += 36.0
	var band: Rect2 = rect
	band.position.y = maxf(rect.position.y, rect.end.y - text)
	band.end.y = rect.end.y
	style.surface(self, band, MediaThemeStyle.SCRIM, radius())
	return band.grow_individual(-PADDING, -14.0, -PADDING, -14.0)


func _draw_badges(rect: Rect2, badges: Array) -> void:
	var shown: Array = badges.slice(0, MAX_BADGES)
	if badges.size() > MAX_BADGES:
		shown.append("+%d" % (badges.size() - MAX_BADGES))
	var x: float = rect.position.x
	for badge: String in shown:
		var width: float = style.regular.get_string_size(
			badge, HORIZONTAL_ALIGNMENT_LEFT, -1, 18).x + 24.0
		var pill: Rect2 = Rect2(x, rect.position.y, width, rect.size.y)
		style.surface(self, pill, style.background, 16)
		style.text(self, pill, badge, 18, style.regular, style.TEXT, HORIZONTAL_ALIGNMENT_CENTER,
			true)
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
			MediaThemeStyle.readable(style.accent) if is_chosen else style.card, 26)
		style.text(self, rect, label, 24, style.bold, style.TEXT, HORIZONTAL_ALIGNMENT_CENTER, true)
		if is_chosen and navigator.in_filters and is_focused():
			style.ring(self, rect, 26)
		x += width + 16.0


func _empty_text() -> String:
	if navigator.library.is_empty():
		return "Add sources"
	return EMPTY_TEXT.get(str(data["bind"]), "No history yet")


func _is_item_focused() -> bool:
	return is_focused() and not navigator.in_filters


func _keep_focused_row_visible() -> void:
	var key: String = navigator.key_of(str(data["id"]))
	var index: int = _items.find_custom(
		func(item: Dictionary) -> bool: return item["key"] == key)
	@warning_ignore("integer_division")
	var row: int = maxi(0, index) / _columns()
	var top: float = row * (_cell_size().y + _gap())
	var bottom: float = top + _cell_size().y
	_scroll = clampf(_scroll, bottom - _area().size.y, top)


func _first_visible() -> int:
	return maxi(0, ceili(_scroll / (_cell_size().y + _gap()))) * _columns()


func _last_visible() -> int:
	var rows: int = floori((_area().size.y + _gap()) / (_cell_size().y + _gap()))
	return _first_visible() + maxi(1, rows) * _columns() - 1


func _area() -> Rect2:
	var top: float = FILTER_HEIGHT + 12.0 if data.get("filterHeader", false) else 0.0
	return Rect2(0.0, top, size.x, size.y - top)


func _cell_size() -> Vector2:
	var width: float = (size.x - _gap() * (_columns() - 1)) / _columns()
	var height: float = _area().size.y
	match data.get("preset"):
		"poster":
			height = minf(height, (height - _gap()) / 2.0)
		"text-list":
			height = minf(height, 128.0)
	return Vector2(width, height)


func _columns() -> int:
	return data.get("columns", maxi(1, _items.size()))


func _gap() -> int:
	return data.get("gap", DEFAULT_GAP)
