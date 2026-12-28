@tool
class_name MediaReaderView
extends MediaNodeView
## Long text, one page at a time. Up and Down leave the reader only at either end.

const PADDING: float = 36.0
## Between two parts of the text.
const GAP: float = 22.0
## Kept from the previous page so the reader does not lose their place.
const OVERLAP_LINES: int = 1


class Line:
	var block: TextParagraph
	var index: int
	var color: Color
	## Its place below the start of the text.
	var top: float
	var height: float


var _lines: Array[Line] = []
## The first line of each page.
var _pages: Array[int] = []


func spoken_name() -> String:
	return bound_text()


func refresh() -> void:
	_lines.clear()
	var y: float = 0.0
	for passage: Dictionary in navigator.library.passages(
			str(data["bind"]), navigator.work, navigator.event):
		var font: Font = style.bold if passage["role"] == "lead" else style.regular
		var usual: int = font_size(30)
		var text_size: int = roundi(usual * 0.87) if passage["role"] == "note" else usual
		var block: TextParagraph = MediaThemeStyle.paragraph(str(passage["text"]),
			size.x - PADDING * 2.0, text_size, font, HORIZONTAL_ALIGNMENT_LEFT)
		for index: int in block.get_line_count():
			var line: Line = Line.new()
			line.block = block
			line.index = index
			line.color = style.muted if passage["role"] == "note" else style.ink
			line.top = y
			line.height = block.get_line_size(index).y
			y += line.height
			_lines.append(line)
		y += GAP
	_pages = _split()
	navigator.reader_pages[str(data["id"])] = _pages.size() - 1
	super()


## Whole lines, so a page never starts partway through one. The last page is a full one.
func _split() -> Array[int]:
	var room: float = size.y - PADDING * 2.0
	var end: float = _lines[-1].top + _lines[-1].height
	var pages: Array[int] = [0]
	while end - _lines[pages[-1]].top > room:
		var next: int = pages[-1] + 1
		while _lines[next].top + _lines[next].height - _lines[pages[-1]].top <= room:
			next += 1
		next = maxi(pages[-1] + 1, next - OVERLAP_LINES)
		while next > pages[-1] + 1 and end - _lines[next - 1].top <= room:
			next -= 1
		pages.append(next)
	return pages


func _draw() -> void:
	var rect: Rect2 = Rect2(Vector2.ZERO, size)
	style.panel(self, rect, panel(style.card), radius())
	var page: int = mini(navigator.page_of(str(data["id"])), _pages.size() - 1)
	var from: float = _lines[_pages[page]].top
	for index: int in range(_pages[page], _lines.size()):
		var line: Line = _lines[index]
		if line.top - from + line.height > size.y - PADDING * 2.0 + 1.0:
			break
		style.line(self, line.block, line.index, Vector2(PADDING, PADDING + line.top - from), line.color)
	if _pages.size() > 1:
		_draw_scrollbar(rect, page)
	if is_focused():
		style.ring(self, rect, radius())


func _draw_scrollbar(rect: Rect2, page: int) -> void:
	var length: float = (rect.size.y - PADDING * 2.0) / _pages.size()
	var bar: Rect2 = Rect2(rect.size.x - 16.0, PADDING + length * page, 6.0, length)
	style.surface(self, bar, style.muted, 3)
