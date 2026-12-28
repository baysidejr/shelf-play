class_name StoreBar
extends StorePart
## Which stores, which games, and the way to a cart. Moving along it changes nothing until Ok.

signal chosen(kind: String, key: String)

const BOTH: String = "gog,steam"
const GAP: float = 16.0
const BETWEEN: float = 48.0
const ITEMS: Array[Dictionary] = [
	{"kind": "stores", "key": BOTH, "label": "GOG and Steam"},
	{"kind": "stores", "key": "gog", "label": "GOG"},
	{"kind": "stores", "key": "steam", "label": "Steam"},
	{"kind": "shelf", "key": "popular", "label": "Popular"},
	{"kind": "shelf", "key": "sale", "label": "On sale"},
	{"kind": "shelf", "key": "new", "label": "New"},
	{"kind": "shelf", "key": "search", "label": "Search"},
	{"kind": "cart", "key": "", "label": "Cart"},
]

var stores: String = BOTH
var shelf: String = "popular"
var place: int = 0


func press(input: String) -> bool:
	match input:
		"left", "right":
			place = clampi(place + (1 if input == "right" else -1), 0, ITEMS.size() - 1)
			refresh()
		"ok":
			chosen.emit(ITEMS[place]["kind"], ITEMS[place]["key"])
		_:
			return false
	return true


func spoken_name() -> String:
	var item: Dictionary = ITEMS[place]
	return "%s%s" % [item["label"], ", chosen" if _is_chosen(item) else ""]


func _is_chosen(item: Dictionary) -> bool:
	return item["key"] == (stores if item["kind"] == "stores" else shelf)


func _draw() -> void:
	var x: float = 0.0
	for index: int in ITEMS.size():
		var item: Dictionary = ITEMS[index]
		if index > 0 and item["kind"] != ITEMS[index - 1]["kind"]:
			x += BETWEEN - GAP
			draw_line(Vector2(x - BETWEEN / 2.0, 12.0), Vector2(x - BETWEEN / 2.0, size.y - 12.0),
				style.muted, 2.0)
		var fill: Color = style.strong if _is_chosen(item) else style.card
		var width: float = draw_pill(Vector2(x, 0.0), str(item["label"]), fill,
			style.on_strong if _is_chosen(item) else style.ink, size.y)
		if has_focus() and index == place:
			style.ring(self, Rect2(x, 0.0, width, size.y), int(size.y / 2.0))
		x += width + GAP
