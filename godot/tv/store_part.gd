class_name StorePart
extends Control
## One part of the Store screen. It draws itself in the colors of the theme on the TV, and takes the remote
## while it has the focus.

const NAMES: Dictionary[String, String] = {"gog": "GOG", "steam": "Steam"}
const SYSTEMS: Dictionary[String, String] = {
	"windows": "Windows", "macos": "macOS", "linux": "Linux"}
const PILL: float = 44.0

var style: MediaThemeStyle
var art: MediaArtCache


func _init(look: MediaThemeStyle, pictures: MediaArtCache, rect: Rect2) -> void:
	style = look
	art = pictures
	position = rect.position
	size = rect.size
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	focus_mode = Control.FOCUS_ALL
	clip_contents = false


func _ready() -> void:
	art.arrived.connect(queue_redraw)
	focus_entered.connect(refresh)
	focus_exited.connect(queue_redraw)


## Applies one remote key, and says whether that did anything here.
func press(_input_name: String) -> bool:
	return false


## The row that a mouse click is on, in a column with one row every `step`. -1 for anything else.
static func clicked(event: InputEvent, step: float, count: int, scrolled: float = 0.0) -> int:
	if event is InputEventMouseButton:
		var click: InputEventMouseButton = event
		var row: int = floori((click.position.y + scrolled) / step)
		if click.pressed and click.button_index == MOUSE_BUTTON_LEFT and row >= 0 and row < count:
			return row
	return -1


## What a screen reader says.
func spoken_name() -> String:
	return ""


func refresh() -> void:
	accessibility_name = spoken_name()
	queue_redraw()


func picture(id: Variant, extent: Vector2, is_whole: bool = false) -> Texture2D:
	if id == null:
		return null
	var zoom: Vector2 = get_viewport_transform().get_scale() * get_global_transform().get_scale()
	return art.picture(MediaArtCache.LIBRARY, str(id), Vector2i((extent * zoom).ceil()), is_whole)


func font_size(usual: int) -> int:
	return roundi(usual * style.text_scale)


## A pill with its width from its text. Returns that width.
func draw_pill(at: Vector2, label: String, fill: Color, color: Color, height: float = PILL) -> float:
	var text_size: int = font_size(24)
	var width: float = style.bold.get_string_size(
		label, HORIZONTAL_ALIGNMENT_LEFT, -1, text_size).x + height * 0.8
	var rect: Rect2 = Rect2(at, Vector2(width, height))
	style.surface(self, rect, fill, int(height / 2.0))
	style.text(self, rect, label, text_size, style.bold, color, HORIZONTAL_ALIGNMENT_CENTER, true)
	return width


static func price_of(offer: Dictionary) -> String:
	if offer["owned"] != null:
		return "In your library"
	var price: Variant = offer["price"]
	if price == null:
		return "Not for sale yet"
	return "Free" if price["isFree"] else str(price["now"])


static func percent_of(offer: Dictionary) -> int:
	return 0 if offer["price"] == null or offer["owned"] != null else int(offer["price"]["percentOff"])


static func is_lowest(game: Dictionary, offer: Dictionary) -> bool:
	return game["lowest"] == offer["store"]


static func spoken_offer(game: Dictionary, offer: Dictionary) -> String:
	var spoken: String = "%s, %s" % [NAMES[offer["store"]], price_of(offer)]
	if percent_of(offer) > 0:
		spoken += ", %d percent off" % percent_of(offer)
	return spoken + (", the lower price" if is_lowest(game, offer) else "")
