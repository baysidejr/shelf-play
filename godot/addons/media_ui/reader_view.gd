@tool
class_name MediaReaderView
extends MediaNodeView
## Long text, one page at a time. Up and Down leave the reader only at either end.

const PADDING: float = 32.0
## Kept from the previous page so the reader does not lose their place.
const OVERLAP_LINES: float = 1.0

var _block: TextParagraph


func spoken_name() -> String:
	return bound_text()


func refresh() -> void:
	_block = MediaThemeStyle.paragraph(bound_text(), size.x - PADDING * 2.0, font_size(30),
		style.regular, HORIZONTAL_ALIGNMENT_LEFT)
	var hidden: float = _block.get_size().y - _page_height()
	navigator.reader_pages[str(data["id"])] = maxi(0, ceili(hidden / _step()))
	super()


func _draw() -> void:
	var rect: Rect2 = Rect2(Vector2.ZERO, size)
	style.surface(self, rect, fill(style.card), radius())
	var page: int = navigator.page_of(str(data["id"]))
	var pages: int = navigator.reader_pages.get(str(data["id"]), 0)
	var hidden: float = maxf(0.0, _block.get_size().y - _page_height())
	var offset: float = minf(page * _step(), hidden)
	var clip: Rect2 = rect.grow(-PADDING)
	var y: float = clip.position.y - offset
	for line: int in _block.get_line_count():
		var height: float = _block.get_line_size(line).y
		if y >= clip.position.y - 1.0 and y + height <= clip.end.y + 1.0:
			_block.draw_line(get_canvas_item(), Vector2(clip.position.x, y), line, style.TEXT)
		y += height
	if pages > 0:
		_draw_scrollbar(rect, page, pages)
	if is_focused():
		style.ring(self, rect, radius())


func _draw_scrollbar(rect: Rect2, page: int, pages: int) -> void:
	var track: float = rect.size.y - PADDING * 2.0
	var length: float = track / float(pages + 1)
	var bar: Rect2 = Rect2(rect.size.x - 14.0, PADDING + length * page, 6.0, length)
	style.surface(self, bar, style.MUTED_TEXT, 3)


func _page_height() -> float:
	return size.y - PADDING * 2.0


## Whole lines, so a page never starts partway through one.
func _step() -> float:
	var line: float = style.regular.get_height(font_size(30))
	return maxf(1.0, floorf(_page_height() / line) - OVERLAP_LINES) * line
