class_name StoreGrid
extends StorePart
## The games of a shelf, each with one price for each store that sells it.

signal opened(game: Dictionary)
## The last rows are near.
signal wants_more

const COLUMNS: int = 4
const GAP: Vector2 = Vector2(32.0, 36.0)
const ART: Vector2 = Vector2(416.0, 236.0)
const TITLE: float = 44.0
const CELL: Vector2 = Vector2(416.0, 236.0 + TITLE + PILL + 12.0)
const ROW: float = CELL.y + GAP.y

var games: Array[Dictionary] = []
var place: int = 0
## What stands here without games.
var message: String = ""

var _scroll: float = 0.0


func start_again(text: String) -> void:
	games.clear()
	place = 0
	_scroll = 0.0
	message = text
	refresh()


func press(input: String) -> bool:
	if input == "ok":
		if not games.is_empty():
			opened.emit(games[place])
		return true
	var step: int = {"left": -1, "right": 1, "up": -COLUMNS, "down": COLUMNS}.get(input, 0)
	@warning_ignore("integer_division")
	var row: int = place / COLUMNS
	@warning_ignore("integer_division")
	var last_row: int = maxi(games.size() - 1, 0) / COLUMNS
	if step == 0 or (input == "up" and row == 0):
		return false
	var next: int = place + step
	if input == "down":
		next = place if row == last_row else mini(next, games.size() - 1)
	@warning_ignore("integer_division")
	if next >= 0 and next < games.size() and (absi(step) > 1 or next / COLUMNS == row):
		place = next
		_scroll = clampf(_scroll, _row_of(place) * ROW + CELL.y - size.y, _row_of(place) * ROW)
		refresh()
	if _row_of(place) >= last_row - 1:
		wants_more.emit()
	return true


func spoken_name() -> String:
	if games.is_empty():
		return message
	var game: Dictionary = games[place]
	var parts: Array[String] = [game["title"]]
	for offer: Dictionary in game["offers"]:
		parts.append(spoken_offer(game, offer))
	return ". ".join(parts)


func _draw() -> void:
	if games.is_empty():
		var rect: Rect2 = Rect2(0.0, 0.0, size.x, 200.0)
		style.surface(self, rect, style.card, style.corner)
		style.text(self, rect.grow(-24.0), message, font_size(28), style.bold, style.ink,
			HORIZONTAL_ALIGNMENT_CENTER, true)
		if has_focus():
			style.ring(self, rect, style.corner)
		return
	var first: int = maxi(0, floori(_scroll / ROW)) * COLUMNS
	var last: int = (ceili((_scroll + size.y) / ROW) + 1) * COLUMNS
	if has_focus():
		style.shadow(self, Rect2(_corner(place), ART), style.corner, 1.0)
	for index: int in range(first, mini(games.size(), last)):
		_draw_game(games[index], _corner(index))
	if has_focus():
		style.ring(self, Rect2(_corner(place), ART), style.corner)


func _draw_game(game: Dictionary, at: Vector2) -> void:
	var rect: Rect2 = Rect2(at, ART)
	style.surface(self, rect, style.card, style.corner)
	var found: Texture2D = picture(game["art"], ART, true)
	if found != null:
		style.cover(self, rect, found, style.corner)
	var percent: int = 0
	for offer: Dictionary in game["offers"]:
		percent = maxi(percent, percent_of(offer))
	if percent > 0:
		draw_pill(at + Vector2(12.0, 12.0), "−%d%%" % percent, style.strong, Color.WHITE, 40.0)
	var title: Rect2 = Rect2(at.x, rect.end.y + 8.0, ART.x, TITLE - 4.0)
	style.text(self, title, str(game["title"]), font_size(26), style.bold)
	var x: float = at.x
	for offer: Dictionary in game["offers"]:
		var label: String = "%s %s" % [NAMES[offer["store"]], _short(offer)]
		var best: bool = is_lowest(game, offer)
		x += 10.0 + draw_pill(Vector2(x, title.end.y + 4.0), label,
			style.ink if best else style.card, style.background if best else style.ink)
	for store: String in game["unknown"]:
		x += 10.0 + draw_pill(
			Vector2(x, title.end.y + 4.0), "%s …" % NAMES[store], style.background, style.muted)


func _corner(index: int) -> Vector2:
	return Vector2(index % COLUMNS * (CELL.x + GAP.x), _row_of(index) * ROW - _scroll)


## Two pills have to fit beside each other.
static func _short(offer: Dictionary) -> String:
	if offer["owned"] != null:
		return "✓ yours"
	return "soon" if offer["price"] == null else price_of(offer)


static func _row_of(index: int) -> int:
	@warning_ignore("integer_division")
	return index / COLUMNS
