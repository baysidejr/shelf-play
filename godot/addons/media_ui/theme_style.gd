@tool
class_name MediaThemeStyle
extends RefCounted
## Colors, type and drawing shared by every component of one theme.

const TEXT: Color = Color.WHITE
const MUTED_TEXT: Color = Color("#c4c4c4")
const OUTER_STROKE: Color = Color("#000000")
const OUTER_STROKE_WIDTH: int = 2
const CORNER_STEPS: int = 8
## Darkens a picture under text. White text on it is readable even over a white picture.
const SCRIM: Color = Color(0.0, 0.0, 0.0, 0.72)
## Normal-size text needs at least this contrast.
const MIN_CONTRAST: float = 4.5

var background: Color
var card: Color
var accent: Color
var focus: Color
var focus_width: int
var corner: int
var lift: float
var focus_seconds: float
var fade_seconds: float
## Enlarges every text size, including the ones a theme sets.
var text_scale: float
var transition: Tween.TransitionType = Tween.TRANS_CUBIC
var easing: Tween.EaseType = Tween.EASE_OUT
var regular: Font = ThemeDB.fallback_font
var bold: Font
var glow: GradientTexture2D
var art: MediaArtCache


func _init(theme: Dictionary, reduced_motion: bool, larger_text: float = 1.0) -> void:
	text_scale = larger_text
	var style: Dictionary = theme["style"]
	background = readable(Color(str(style["background"])), MUTED_TEXT)
	card = Color(str(style["card"]))
	while contrast(raised(card), MUTED_TEXT) < MIN_CONTRAST:
		card = card.darkened(0.04)
	accent = Color(str(style["accent"]))
	focus = Color(str(style["focus"]))
	focus_width = style["focusWidth"]
	corner = style["corner"]
	var motion: Dictionary = theme["motion"]
	if not reduced_motion:
		lift = motion["liftPx"]
		focus_seconds = float(motion["focusMs"]) / 1000.0
		fade_seconds = float(motion["fadeMs"]) / 1000.0
	match motion["curve"]:
		"linear":
			transition = Tween.TRANS_LINEAR
		"ease-in-out":
			easing = Tween.EASE_IN_OUT
	var variation: FontVariation = FontVariation.new()
	variation.base_font = regular
	variation.variation_embolden = 0.7
	bold = variation
	var gradient: Gradient = Gradient.new()
	gradient.set_color(0, Color(accent, 0.75))
	gradient.set_color(1, Color(accent, 0.0))
	glow = GradientTexture2D.new()
	glow.gradient = gradient
	glow.fill = GradientTexture2D.FILL_RADIAL
	glow.fill_from = Vector2(0.5, 0.5)
	glow.fill_to = Vector2(1.0, 0.5)


## The same hue, darkened until light text on it is readable.
static func readable(color: Color, on_it: Color = TEXT) -> Color:
	var result: Color = color
	while contrast(result, on_it) < MIN_CONTRAST:
		result = result.darkened(0.04)
	return result


## The surface of the current item in a list.
static func raised(color: Color) -> Color:
	return color.lightened(0.12)


## The WCAG contrast ratio, from 1 to 21.
static func contrast(one: Color, other: Color) -> float:
	var lights: Array[float] = [_luminance(one), _luminance(other)]
	return (lights.max() + 0.05) / (lights.min() + 0.05)


static func _luminance(color: Color) -> float:
	var linear: Color = color.srgb_to_linear()
	return 0.2126 * linear.r + 0.7152 * linear.g + 0.0722 * linear.b


func surface(canvas: CanvasItem, rect: Rect2, color: Color, radius: int) -> void:
	var box: StyleBoxFlat = StyleBoxFlat.new()
	box.bg_color = color
	box.set_corner_radius_all(radius)
	canvas.draw_style_box(box, rect)


## Fills a rectangle with a picture that already has its shape.
func picture(
	canvas: CanvasItem, rect: Rect2, texture: Texture2D, radius: int, alpha: float = 1.0
) -> void:
	var points: PackedVector2Array = _rounded(rect, minf(radius, minf(rect.size.x, rect.size.y) / 2.0))
	var spots: PackedVector2Array = []
	for point: Vector2 in points:
		spots.append((point - rect.position) / rect.size)
	canvas.draw_colored_polygon(points, Color(1.0, 1.0, 1.0, alpha), spots, texture)


## A light ring with a dark edge, so it stays visible over any artwork.
func ring(canvas: CanvasItem, rect: Rect2, radius: int) -> void:
	_outline(canvas, rect, radius, focus_width + OUTER_STROKE_WIDTH, OUTER_STROKE)
	_outline(canvas, rect, radius, focus_width, focus)


## Draws wrapped text, shortened with an ellipsis to fit. Returns the height it used.
func text(
	canvas: CanvasItem,
	rect: Rect2,
	value: String,
	size: int,
	font: Font = regular,
	color: Color = TEXT,
	alignment: HorizontalAlignment = HORIZONTAL_ALIGNMENT_LEFT,
	centered: bool = false
) -> float:
	var block: TextParagraph = paragraph(value, rect.size.x, size, font, alignment)
	block.max_lines_visible = maxi(1, floori(rect.size.y / font.get_height(size)))
	block.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	var height: float = block.get_size().y
	var offset: float = maxf(0.0, (rect.size.y - height) / 2.0) if centered else 0.0
	block.draw(canvas.get_canvas_item(), rect.position + Vector2(0.0, offset), color)
	return height


## Draws one line of a paragraph.
func line(canvas: CanvasItem, block: TextParagraph, index: int, at: Vector2) -> void:
	block.draw_line(canvas.get_canvas_item(), at, index, TEXT)


static func paragraph(
	value: String, width: float, size: int, font: Font, alignment: HorizontalAlignment
) -> TextParagraph:
	var block: TextParagraph = TextParagraph.new()
	block.width = width
	block.alignment = alignment
	block.add_string(value, font, size)
	return block


static func _rounded(rect: Rect2, radius: float) -> PackedVector2Array:
	if radius < 1.0:
		return [rect.position, Vector2(rect.end.x, rect.position.y), rect.end,
			Vector2(rect.position.x, rect.end.y)]
	var points: PackedVector2Array = []
	var inner: Rect2 = rect.grow(-radius)
	var centers: Array[Vector2] = [inner.end, Vector2(inner.position.x, inner.end.y),
		inner.position, Vector2(inner.end.x, inner.position.y)]
	for corner: int in 4:
		for step: int in CORNER_STEPS + 1:
			var angle: float = (corner + float(step) / CORNER_STEPS) * PI / 2.0
			points.append(centers[corner] + Vector2.from_angle(angle) * radius)
	return points


static func _outline(
	canvas: CanvasItem, rect: Rect2, radius: int, width: int, color: Color
) -> void:
	var box: StyleBoxFlat = StyleBoxFlat.new()
	box.draw_center = false
	box.border_color = color
	box.set_border_width_all(width)
	box.set_corner_radius_all(radius + width)
	canvas.draw_style_box(box, rect.grow(width))
