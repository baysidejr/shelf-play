@tool
class_name MediaThemeStyle
extends RefCounted
## Colors, type and drawing shared by every component of one theme.

const TEXT: Color = Color.WHITE
const MUTED_TEXT: Color = Color("#c4c4c4")
## The same two for a theme with light pages.
const DARK_TEXT: Color = Color("#262626")
const MUTED_DARK_TEXT: Color = Color("#5a5a5a")
const FONTS: Dictionary[String, String] = {
	"open-sans": "res://addons/media_ui/fonts/open-sans.ttf",
	"google-sans-flex": "res://addons/media_ui/fonts/google-sans-flex.ttf",
	"figtree": "res://addons/media_ui/fonts/figtree.ttf",
	"nunito-sans": "res://addons/media_ui/fonts/nunito-sans.ttf",
}
const REGULAR_WEIGHT: int = 450
const BOLD_WEIGHT: int = 650
const OUTER_STROKE: Color = Color("#000000")
const OUTER_STROKE_WIDTH: int = 2
## The covers of the stores differ by this much in their shape, and nobody sees it when they are evened out.
const SAME_SHAPE: float = 1.07
const CORNER_STEPS: int = 8
## Darkens a picture under text. White text on it is readable even over a white picture.
const SCRIM: Color = Color(0.0, 0.0, 0.0, 0.72)
## Enough for white text, but not for muted text.
const LIGHT_SCRIM: Color = Color(0.0, 0.0, 0.0, 0.57)
const LEAST_SCRIM: float = 0.25
## How much of the page's own color dark text needs over a picture.
const PALE_SCRIM: float = 0.68
const SCRIM_END: Color = Color(0.0, 0.0, 0.0, 0.86)
## Lightens the top of a card a little.
const SHEEN: float = 0.05
## How much of the selected title's colors shows at the top of a page.
const AMBIENCE: float = 0.8
const SHADOW: Color = Color(0.0, 0.0, 0.0, 0.55)
const SHADOW_SIZE: int = 28
## Normal-size text needs at least this contrast.
const MIN_CONTRAST: float = 4.5

## Whether pages are light, with dark text on them.
var is_light: bool
## Every text, and text that matters less.
var ink: Color = TEXT
var muted: Color = MUTED_TEXT
var background: Color
var card: Color
## The card of the current item in a list.
var raised_card: Color
var accent: Color
## The accent, dark enough for light text on it, which is `on_strong`.
var strong: Color
var on_strong: Color = TEXT
## The accent as the color of a text on the page.
var link: Color
var focus: Color
var focus_width: int
## Space between a focused item and its outline.
var focus_gap: int
var corner: int
var lift: float
## How much larger a focused item gets, from 0 to 1.
var grow: float
## Whether the background takes the colors of the selected title's artwork.
var ambient: bool
var focus_seconds: float
var fade_seconds: float
## The name of the set of sounds.
var sounds: String
var shadow_color: Color = SHADOW
## Enlarges every text size, including the ones a theme sets.
var text_scale: float
var transition: Tween.TransitionType = Tween.TRANS_CUBIC
var easing: Tween.EaseType = Tween.EASE_OUT
var regular: Font
var bold: Font
var glow: GradientTexture2D
## From nothing at the top to the dark that text over a picture needs, below its middle.
var scrim: GradientTexture2D
## The same for text at the top of a picture.
var top_scrim: GradientTexture2D
var left_scrim: GradientTexture2D
var bottom_scrim: GradientTexture2D
var sheen: GradientTexture2D
## The colors of the selected title, once they are ready. See `page`.
var ambience: Texture2D
var art: MediaArtCache


func _init(theme: Dictionary, reduced_motion: bool, larger_text: float = 1.0) -> void:
	text_scale = larger_text
	var style: Dictionary = theme["style"]
	is_light = style.get("textTone", "light") == "dark"
	if is_light:
		ink = DARK_TEXT
		muted = MUTED_DARK_TEXT
		shadow_color = Color(SHADOW, 0.25)
	background = readable(Color(str(style["background"])), muted)
	card = Color(str(style["card"]))
	accent = Color(str(style["accent"]))
	while contrast(raised(card) if is_light else raised(card).lightened(SHEEN), muted) < MIN_CONTRAST:
		card = card.lightened(0.04) if is_light else card.darkened(0.04)
	raised_card = raised(card)
	strong = readable_panel(accent, on_strong)
	link = accent
	while contrast(link, background) < MIN_CONTRAST:
		link = link.darkened(0.04) if is_light else link.lightened(0.04)
	focus = Color(str(style["focus"]))
	focus_width = style["focusWidth"]
	focus_gap = style.get("focusGap", 0)
	corner = style["corner"]
	sounds = style.get("sounds", "glow")
	# The colors of an artwork are made dark for light text.
	ambient = style.get("ambient", false) and not is_light
	var motion: Dictionary = theme["motion"]
	if not reduced_motion:
		lift = motion["liftPx"]
		grow = float(motion.get("growPercent", 0)) / 100.0
		focus_seconds = float(motion["focusMs"]) / 1000.0
		fade_seconds = float(motion["fadeMs"]) / 1000.0
	match motion["curve"]:
		"linear":
			transition = Tween.TRANS_LINEAR
		"ease-in-out":
			easing = Tween.EASE_IN_OUT
	var family: FontFile = load(FONTS[style.get("font", "open-sans")])
	regular = _weighted(family, REGULAR_WEIGHT)
	bold = _weighted(family, BOLD_WEIGHT)
	glow = _shade([0.0, 1.0], [Color(accent, 0.75), Color(accent, 0.0)])
	glow.fill = GradientTexture2D.FILL_RADIAL
	glow.fill_from = Vector2(0.5, 0.5)
	glow.fill_to = Vector2(1.0, 0.5)
	var veil: Color = Color(background, PALE_SCRIM) if is_light else LIGHT_SCRIM
	top_scrim = _shade([0.0, 0.55, 1.0], [veil, veil, Color(veil, 0.0)])
	left_scrim = _shade([0.0, 0.57, 1.0], [veil, veil, Color(veil, 0.0)])
	left_scrim.fill_to = Vector2.RIGHT
	left_scrim.width = 512
	bottom_scrim = _shade([0.0, 0.45], [Color(veil, 0.0), veil])
	scrim = _shade([0.0, 0.45, 1.0], [Color(SCRIM, 0.0), SCRIM, SCRIM_END])
	sheen = _shade([0.0, 0.6], [Color(1.0, 1.0, 1.0, SHEEN), Color(1.0, 1.0, 1.0, 0.0)])


static func _weighted(family: FontFile, weight: int) -> FontVariation:
	var font: FontVariation = FontVariation.new()
	font.base_font = family
	font.variation_opentype = {TextServerManager.get_primary_interface().name_to_tag("wght"): weight}
	# For letters that the typeface does not have.
	font.fallbacks = [ThemeDB.fallback_font]
	return font


## A gradient from top to bottom.
static func _shade(offsets: Array[float], colors: Array[Color]) -> GradientTexture2D:
	var gradient: Gradient = Gradient.new()
	gradient.offsets = PackedFloat32Array(offsets)
	gradient.colors = PackedColorArray(colors)
	var texture: GradientTexture2D = GradientTexture2D.new()
	texture.gradient = gradient
	texture.height = 256
	texture.fill_from = Vector2.ZERO
	texture.fill_to = Vector2(0.0, 1.0)
	return texture


## The same hue, made darker for light text or lighter for dark text until that is readable on it.
static func readable(color: Color, on_it: Color = TEXT) -> Color:
	var result: Color = color
	var is_dark_text: bool = _luminance(on_it) < 0.2
	while contrast(result, on_it) < MIN_CONTRAST:
		result = result.lightened(0.04) if is_dark_text else result.darkened(0.04)
	return result


## `readable` for a `panel`, which is lighter at its top.
static func readable_panel(color: Color, on_it: Color = TEXT) -> Color:
	if _luminance(on_it) < 0.2:
		return readable(color, on_it)
	var result: Color = color
	while contrast(result.lightened(SHEEN), on_it) < MIN_CONTRAST:
		result = result.darkened(0.04)
	return result


## The surface of the current item in a list.
func raised(color: Color) -> Color:
	return color.lerp(accent, 0.14) if is_light else color.lightened(0.12)


## The WCAG contrast ratio, from 1 to 21.
static func contrast(one: Color, other: Color) -> float:
	var lights: Array[float] = [_luminance(one), _luminance(other)]
	return (lights.max() + 0.05) / (lights.min() + 0.05)


static func _luminance(color: Color) -> float:
	var linear: Color = color.srgb_to_linear()
	return 0.2126 * linear.r + 0.7152 * linear.g + 0.0722 * linear.b


## Fills a whole page. `before` is what it showed until now, while `amount` goes from 0 to 1.
func page(
	canvas: CanvasItem, rect: Rect2, before: Texture2D = null, amount: float = 1.0
) -> void:
	canvas.draw_rect(rect, background)
	if amount < 1.0:
		fade_out(canvas, rect, before, AMBIENCE * (1.0 - amount), 0.25)
	fade_out(canvas, rect, ambience, AMBIENCE * amount, 0.25)


## Draws a picture that gets weaker toward the bottom. `left` is the part of `alpha` that stays.
func fade_out(
	canvas: CanvasItem, rect: Rect2, texture: Texture2D, alpha: float, left: float = 0.0
) -> void:
	if texture == null or alpha <= 0.0:
		return
	var top: Color = Color(1.0, 1.0, 1.0, alpha)
	var bottom: Color = Color(1.0, 1.0, 1.0, alpha * left)
	canvas.draw_polygon(
		[rect.position, Vector2(rect.end.x, rect.position.y), rect.end,
			Vector2(rect.position.x, rect.end.y)],
		[top, top, bottom, bottom], [Vector2.ZERO, Vector2.RIGHT, Vector2.ONE, Vector2.DOWN], texture)


## The colors of a title and of its smaller text. Over a picture they are always light.
func inks(over_picture: bool) -> Array[Color]:
	var light: Array[Color] = [TEXT, MUTED_TEXT]
	var own: Array[Color] = [ink, muted]
	return light if over_picture else own


func surface(canvas: CanvasItem, rect: Rect2, color: Color, radius: int) -> void:
	var box: StyleBoxFlat = StyleBoxFlat.new()
	box.bg_color = color
	box.set_corner_radius_all(radius)
	canvas.draw_style_box(box, rect)


## A surface that catches a little light at its top.
func panel(canvas: CanvasItem, rect: Rect2, color: Color, radius: int) -> void:
	surface(canvas, rect, color, radius)
	picture(canvas, rect, sheen, radius, color.a)


## What lifts a focused item off the page. `amount` goes from 0 to 1.
func shadow(canvas: CanvasItem, rect: Rect2, radius: int, amount: float) -> void:
	if amount <= 0.0:
		return
	var box: StyleBoxFlat = StyleBoxFlat.new()
	box.bg_color = Color(shadow_color, shadow_color.a * amount)
	box.set_corner_radius_all(radius)
	box.shadow_color = Color(shadow_color, shadow_color.a * amount)
	box.shadow_size = SHADOW_SIZE
	box.shadow_offset = Vector2(0.0, 10.0)
	canvas.draw_style_box(box, rect)


## Darkens a part of a wallpaper, as much as white text on it needs. A dark picture stays as it is.
## On a light page, the wallpaper takes the page's color instead.
func shade_wallpaper(canvas: CanvasItem, art: Texture2D, region: String, gradient: Texture2D,
	rect: Rect2, alpha: float
) -> void:
	var light: float = art.get_meta(region, 1.0)
	var needed: float = clampf(1.0 - 0.42 / maxf(light, 0.01), LEAST_SCRIM, LIGHT_SCRIM.a)
	var share: float = 1.0 if is_light else needed / LIGHT_SCRIM.a
	canvas.draw_texture_rect(gradient, rect, false, Color(1.0, 1.0, 1.0, share * alpha))


## Darkens the lower part of a picture, where text stands on it. `top` is where that text begins.
func shade(canvas: CanvasItem, rect: Rect2, top: float, radius: int) -> void:
	# The gradient is dark enough from 45% of its height.
	var start: float = maxf(rect.position.y, rect.end.y - (rect.end.y - top) / 0.55)
	if start > rect.position.y:
		picture(canvas, Rect2(rect.position.x, start, rect.size.x, rect.end.y - start), scrim, radius)
	else:
		surface(canvas, rect, SCRIM, radius)


## Fills a rectangle with a picture that already has its shape.
func picture(
	canvas: CanvasItem, rect: Rect2, texture: Texture2D, radius: int, alpha: float = 1.0
) -> void:
	var points: PackedVector2Array = _rounded(rect, minf(radius, minf(rect.size.x, rect.size.y) / 2.0))
	_draw_textured(canvas, points, rect, texture, alpha)


## Shows all of a picture in a rectangle, as large as it fits into `room`, which is all of it by default.
## The picture's own soft colors fill what is left. `at` says where it stands in the room, from 0 to 1.
func cover(
	canvas: CanvasItem, rect: Rect2, texture: Texture2D, radius: int, alpha: float = 1.0,
	room: Rect2 = rect, at: Vector2 = Vector2(0.5, 0.5)
) -> void:
	if room == rect and has_shape(texture, rect.size):
		picture(canvas, rect, texture, radius, alpha)
		return
	if texture.has_meta(MediaArtCache.SOFT):
		picture(canvas, rect, texture.get_meta(MediaArtCache.SOFT), radius, alpha)
	var whole: Vector2 = texture.get_size()
	whole *= minf(room.size.x / whole.x, room.size.y / whole.y)
	var place: Rect2 = Rect2(room.position + (room.size - whole) * at, whole)
	var outside: PackedVector2Array = _rounded(rect, minf(radius, minf(rect.size.x, rect.size.y) / 2.0))
	for points: PackedVector2Array in Geometry2D.intersect_polygons(outside, _rounded(place, 0.0)):
		_draw_textured(canvas, points, place, texture, alpha)


## Whether a picture fills a box of this size without a visible change of its shape.
static func has_shape(texture: Texture2D, box: Vector2) -> bool:
	var ratio: float = texture.get_size().aspect() / box.aspect()
	return maxf(ratio, 1.0 / ratio) <= SAME_SHAPE


static func _draw_textured(
	canvas: CanvasItem, points: PackedVector2Array, place: Rect2, texture: Texture2D, alpha: float
) -> void:
	var spots: PackedVector2Array = []
	for point: Vector2 in points:
		spots.append((point - place.position) / place.size)
	canvas.draw_colored_polygon(points, Color(1.0, 1.0, 1.0, alpha), spots, texture)


## A light ring with a dark edge, so it stays visible over any artwork.
func ring(canvas: CanvasItem, rect: Rect2, radius: int) -> void:
	var around: Rect2 = rect.grow(focus_gap)
	_outline(canvas, around, radius + focus_gap, focus_width + OUTER_STROKE_WIDTH,
		Color(OUTER_STROKE, 0.5 if is_light else 1.0))
	_outline(canvas, around, radius + focus_gap, focus_width, focus)


## Draws wrapped text, shortened with an ellipsis to fit. Returns the height it used.
func text(
	canvas: CanvasItem,
	rect: Rect2,
	value: String,
	size: int,
	font: Font = regular,
	color: Color = ink,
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
func line(
	canvas: CanvasItem, block: TextParagraph, index: int, at: Vector2, color: Color = ink
) -> void:
	block.draw_line(canvas.get_canvas_item(), at, index, color)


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
