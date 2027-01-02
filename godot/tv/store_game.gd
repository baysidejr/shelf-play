class_name StoreGame
extends StorePart
## One game, with the same room for each store and a button that puts it into that store's cart.

signal wanted(offer: Dictionary)

const EDGE: float = 80.0
const HERO: float = 640.0
## Text stands on it.
const HERO_STRENGTH: float = 0.24
## Dark text needs more of the page behind it.
const PALE_STRENGTH: float = 0.1
const ART: Vector2 = Vector2(616.0, 348.0)
const PANEL_TOP: float = 600.0
const PANEL_HEIGHT: float = 320.0
const GAP: float = 32.0
const BUTTON: Vector2 = Vector2(400.0, 88.0)
const NOTE: String = ("The store opens with the game in its cart. You sign in and pay there, on the "
	+ "store's own pages. The cart has the final price.")

var game: Dictionary
## The stores that somebody looks at, also when one of them does not sell this game.
var stores: PackedStringArray
var place: int = 0


func show_game(new: Dictionary, in_stores: PackedStringArray) -> void:
	game = new
	stores = in_stores
	place = 0
	var offers: Array = game["offers"]
	for index: int in offers.size():
		if is_lowest(game, offers[index]):
			place = index
	refresh()


func press(input: String) -> bool:
	var offers: Array = game["offers"]
	match input:
		"left", "right":
			place = clampi(place + (1 if input == "right" else -1), 0, offers.size() - 1)
			refresh()
		"ok":
			wanted.emit(offers[place])
		"up", "down":
			pass
		_:
			return false
	return true


func spoken_name() -> String:
	var offer: Dictionary = game["offers"][place]
	return "%s. %s. %s" % [game["title"], spoken_offer(game, offer), label_of(offer)]


## Whether its button puts the game into the cart, instead of only showing its page.
static func goes_into_cart(offer: Dictionary) -> bool:
	return offer["owned"] == null and offer["price"] != null and not offer["price"]["isFree"]


static func label_of(offer: Dictionary) -> String:
	var store: String = NAMES[offer["store"]]
	if goes_into_cart(offer):
		return "Add to %s cart" % store
	if offer["owned"] == null and offer["price"] != null:
		return "Get it on %s" % store
	return "See it on %s" % store


func _draw() -> void:
	style.page(self, Rect2(Vector2.ZERO, size))
	var hero: Rect2 = Rect2(0.0, 0.0, size.x, HERO)
	var wide: Texture2D = picture(game["backdrop"], hero.size)
	style.fade_out(self, hero, wide, PALE_STRENGTH if style.is_light else HERO_STRENGTH)
	var frame: Rect2 = Rect2(Vector2(EDGE, 120.0), ART)
	style.shadow(self, frame, style.corner, 1.0)
	style.surface(self, frame, style.card, style.corner)
	var found: Texture2D = picture(game["art"], ART, true)
	if found != null:
		style.cover(self, frame, found, style.corner)
	_draw_text(Rect2(frame.end.x + 48.0, frame.position.y, size.x - EDGE - frame.end.x - 48.0, ART.y))
	var width: float = (size.x - 2.0 * EDGE - (stores.size() - 1) * GAP) / stores.size()
	for index: int in stores.size():
		_draw_store(stores[index], Rect2(
			EDGE + index * (width + GAP), PANEL_TOP, width, PANEL_HEIGHT))
	style.text(self, Rect2(EDGE, PANEL_TOP + PANEL_HEIGHT + 28.0, size.x - 2.0 * EDGE, 80.0), NOTE,
		font_size(24), style.regular, style.muted)


func _draw_text(area: Rect2) -> void:
	var used: float = style.text(self, Rect2(area.position, Vector2(area.size.x, 150.0)),
		str(game["title"]), font_size(52), style.bold)
	var facts: Array[String] = []
	if game["year"] != null:
		facts.append(str(int(game["year"])))
	if game["madeBy"] != null:
		facts.append(game["madeBy"])
	area = area.grow_individual(0.0, -used - 12.0, 0.0, 0.0)
	used = style.text(self, Rect2(area.position, Vector2(area.size.x, 44.0)), " • ".join(facts),
		font_size(26), style.regular, style.muted)
	area = area.grow_individual(0.0, -used - 16.0, 0.0, 0.0)
	if game["summary"] != null:
		style.text(self, area, str(game["summary"]), font_size(28))


func _draw_store(store: String, rect: Rect2) -> void:
	style.panel(self, rect, style.card, style.corner)
	var inner: Rect2 = rect.grow(-32.0)
	style.text(self, inner, NAMES[store], font_size(36), style.bold)
	var offers: Array = game["offers"]
	var index: int = offers.find_custom(func(one: Dictionary) -> bool: return one["store"] == store)
	if index < 0:
		var unsure: bool = store in game["unknown"]
		style.text(self, inner.grow_individual(0.0, -72.0, 0.0, 0.0),
			"%s did not say yet whether it sells this game." % NAMES[store] if unsure
			else "Not found on %s." % NAMES[store],
			font_size(28), style.regular, style.muted)
		return
	var offer: Dictionary = offers[index]
	if is_lowest(game, offer):
		draw_pill(Vector2(inner.end.x - 170.0, inner.position.y), "Lower price", style.ink, style.background)
	var y: float = inner.position.y + 64.0
	var price: String = price_of(offer)
	var price_size: int = font_size(64 if price.length() < 14 else 44)
	style.text(self, Rect2(inner.position.x, y, inner.size.x, 92.0), price, price_size, style.bold)
	var beside: float = inner.position.x + 28.0 + style.bold.get_string_size(
		price, HORIZONTAL_ALIGNMENT_LEFT, -1, price_size).x
	if percent_of(offer) > 0:
		_draw_discount(offer, Vector2(beside, y + 24.0))
	var button: Rect2 = Rect2(inner.end - BUTTON, BUTTON)
	var facts: Array[String] = []
	# Games for Linux and for Windows both run here.
	if offer["systems"] == ["macos"]:
		facts.append("only for macOS")
	if _years_differ() and offer["year"] != null:
		facts.append("released %d" % int(offer["year"]))
	style.text(self, Rect2(inner.position.x, button.position.y,
		button.position.x - inner.position.x - 24.0, button.size.y), ", ".join(facts), font_size(24),
		style.regular, style.muted, HORIZONTAL_ALIGNMENT_LEFT, true)
	if has_focus() and index == place:
		style.shadow(self, button, style.corner, 1.0)
	style.panel(self, button, style.strong, style.corner)
	style.text(self, button, label_of(offer), font_size(28), style.bold, style.on_strong,
		HORIZONTAL_ALIGNMENT_CENTER, true)
	if has_focus() and index == place:
		style.ring(self, button, style.corner)


## The old price with a line through it.
func _draw_discount(offer: Dictionary, at: Vector2) -> void:
	var before: String = str(offer["price"]["before"])
	var extent: Vector2 = style.regular.get_string_size(
		before, HORIZONTAL_ALIGNMENT_LEFT, -1, font_size(30))
	style.text(self, Rect2(at, extent + Vector2(8.0, 8.0)), before, font_size(30), style.regular,
		style.muted)
	var middle: float = at.y + extent.y * 0.55
	draw_line(Vector2(at.x, middle), Vector2(at.x + extent.x, middle), style.muted, 3.0)
	draw_pill(at + Vector2(extent.x + 20.0, 0.0), "−%d%%" % percent_of(offer), style.strong, Color.WHITE)


## An old game and its remake can have one name.
func _years_differ() -> bool:
	var years: Array = []
	for offer: Dictionary in game["offers"]:
		years.append(offer["year"])
	return (years.size() > 1 and not years.has(null) and absf(float(years[0]) - float(years[1])) > 1.0)
