class_name StoreScreen
extends Control
## Games from GOG and Steam in one place, both, or one of them alone. It looks like the theme on the TV.
## Buying happens on the store's own pages, which the service opens in front of this.

signal closed

const FOLDER: String = "user://store_pictures"
const KEEP_SECONDS: int = 14 * 24 * 60 * 60
const EDGE: float = 80.0
const TOP: float = 240.0
## A store that was slow has answered by then.
const ASK_AGAIN_SECONDS: float = 4.0

## The same as last time, until the app closes.
static var _stores: String = StoreBar.BOTH

var host: LiveHost
var bar: StoreBar
var grid: StoreGrid
var keys: StoreKeys
var game: StoreGame

var _style: MediaThemeStyle
var _query: String = ""
## Counts what was asked for, so that a late answer to something else is left out.
var _asked: int = 0
## `null` after the last page.
var _next: Variant = null
var _is_loading: bool = false
var _is_opening: bool = false
## Which stores don't answer.
var _silent: Array = []


func _init(live: LiveHost, style: MediaThemeStyle) -> void:
	host = live
	_style = style
	size = Vector2(1920.0, 1080.0)
	clip_contents = true
	_forget_old_pictures()
	var pictures: LiveArt = LiveArt.new(live.client, [], FOLDER)
	var width: float = size.x - 2.0 * EDGE
	bar = StoreBar.new(style, pictures, Rect2(EDGE, 136.0, width, 60.0))
	bar.stores = _stores
	bar.chosen.connect(_choose)
	grid = StoreGrid.new(style, pictures, Rect2(EDGE, TOP, width, size.y - TOP - 32.0))
	grid.opened.connect(_open_game)
	grid.wants_more.connect(_load_more)
	keys = StoreKeys.new(style, pictures, Rect2(EDGE, TOP + 24.0, width, 700.0))
	keys.entered.connect(_search)
	keys.hide()
	game = StoreGame.new(style, pictures, Rect2(Vector2.ZERO, size))
	game.wanted.connect(_buy)
	game.hide()
	for part: StorePart in [grid, keys, bar, game]:
		add_child(part)


func _ready() -> void:
	grid.grab_focus()
	load_shelf()


func _draw() -> void:
	draw_rect(Rect2(Vector2.ZERO, size), _style.background)
	_style.text(self, Rect2(EDGE, 48.0, 800.0, 72.0), "Store", 48, _style.bold)
	var line: String = ""
	if not _silent.is_empty() and not grid.games.is_empty():
		line = "%s does not answer now." % StorePart.NAMES[_silent[0]]
	elif bar.shelf == "search" and not keys.visible:
		line = "Results for “%s”" % _query
	_style.text(self, Rect2(size.x - EDGE - 900.0, 64.0, 900.0, 44.0), line, 28, _style.regular,
		_style.MUTED_TEXT, HORIZONTAL_ALIGNMENT_RIGHT)


## Remote keys go here while no sheet is open.
func press(input: String) -> void:
	if input.is_empty() or _is_opening:
		return
	var part: StorePart = _focused()
	if input == "back":
		_go_back(part)
	elif input == "home":
		closed.emit()
	elif part.press(input):
		pass
	elif input == "down" and part == bar:
		_below().grab_focus()
	elif input == "up" and part != game:
		bar.grab_focus()


func _input(event: InputEvent) -> void:
	if host.sheet != null or event is InputEventMouse:
		return
	if event is InputEventKey and keys.has_focus() and keys.type(event as InputEventKey):
		get_viewport().set_input_as_handled()
		return
	var input: String = MediaRemoteInput.read(event)
	if not input.is_empty():
		get_viewport().set_input_as_handled()
		press(input)


## Takes the focus back after a sheet.
func take_focus() -> void:
	if game.visible:
		game.grab_focus()
	else:
		_below().grab_focus()


func load_shelf() -> void:
	_next = null
	_silent = []
	_is_loading = false
	grid.start_again("Asking %s…" % " and ".join(_names()))
	queue_redraw()
	await _load(1)


func _focused() -> StorePart:
	for part: StorePart in [game, bar, keys]:
		if part.visible and part.has_focus():
			return part
	return grid


func _below() -> StorePart:
	return keys if keys.visible else grid


func _go_back(part: StorePart) -> void:
	if part == game:
		game.hide()
		grid.grab_focus()
	elif part == grid and bar.shelf == "search":
		_show_keys(true)
	else:
		closed.emit()


func _choose(kind: String, key: String) -> void:
	match kind:
		"stores":
			bar.stores = key
			_stores = key
			bar.refresh()
			if not keys.visible:
				load_shelf()
		"shelf":
			bar.shelf = key
			bar.refresh()
			_show_keys(key == "search")
			if key != "search":
				load_shelf()
		"cart":
			await _open_cart()


func _show_keys(shown: bool) -> void:
	_asked += 1
	keys.visible = shown
	grid.visible = not shown
	if shown:
		keys.grab_focus()
	queue_redraw()


func _search(text: String) -> void:
	_query = text
	_show_keys(false)
	grid.grab_focus()
	load_shelf()


func _names() -> Array[String]:
	var names: Array[String] = []
	for store: String in bar.stores.split(","):
		names.append(StorePart.NAMES[store])
	return names


func _load_more() -> void:
	if _next != null and not _is_loading:
		_load(int(_next))


func _path(page: int) -> String:
	var path: String = "/store?stores=%s&shelf=%s&page=%d" % [bar.stores, bar.shelf, page]
	if bar.shelf == "search":
		path += "&query=" + _query.uri_encode()
	# Such as `en_US`. Settings has another one if this is wrong.
	var parts: PackedStringArray = OS.get_locale().split("_")
	return path + ("&country=" + parts[-1].left(2) if parts.size() > 1 else "")


func _load(page: int) -> void:
	_asked += 1
	var asked: int = _asked
	_is_loading = true
	var path: String = _path(page)
	var reply: Dictionary = await host.client.read(path)
	if asked != _asked or not is_inside_tree():
		return
	_is_loading = false
	if reply["status"] != 200:
		grid.message = "The stores could not be asked. Try again in a moment."
		grid.refresh()
		return
	var answer: Dictionary = reply["body"]
	_next = answer["next"]
	_silent = answer["silent"]
	_add(answer["games"])
	if grid.games.is_empty():
		grid.message = _why_empty()
	grid.refresh()
	queue_redraw()
	if (answer["games"] as Array).any(_is_unsure):
		await get_tree().create_timer(ASK_AGAIN_SECONDS).timeout
		if is_inside_tree() and asked == _asked:
			await _fill_in(path, asked)


func _why_empty() -> String:
	if _silent.size() == _names().size():
		return "%s can't be reached. Is this computer online?" % " and ".join(_names())
	return "Nothing was found for “%s”." % _query if bar.shelf == "search" else "Nothing is here now."


## A game can be on one page of GOG and on another one of Steam.
func _add(found: Array) -> void:
	for new: Dictionary in found:
		if _place_of(new) < 0:
			grid.games.append(new)


func _place_of(wanted: Dictionary) -> int:
	return grid.games.find_custom(func(known: Dictionary) -> bool:
		return _offers(known).any(func(offer: String) -> bool: return offer in _offers(wanted)))


static func _offers(of_game: Dictionary) -> Array[String]:
	var names: Array[String] = []
	for offer: Dictionary in of_game["offers"]:
		names.append("%s %s" % [offer["store"], offer["id"]])
	return names


static func _is_unsure(one: Dictionary) -> bool:
	return one["unknown"] != []


func _fill_in(path: String, asked: int) -> void:
	var reply: Dictionary = await host.client.read(path)
	if asked != _asked or not is_inside_tree() or reply["status"] != 200:
		return
	for new: Dictionary in reply["body"]["games"]:
		var place: int = _place_of(new)
		if place >= 0:
			grid.games[place] = new
	grid.refresh()


func _open_game(chosen: Dictionary) -> void:
	game.show_game(chosen, bar.stores.split(","))
	game.show()
	game.grab_focus()


func _buy(offer: Dictionary) -> void:
	await _visit(str(offer["store"]), offer["id"])


func _open_cart() -> void:
	var stores: PackedStringArray = bar.stores.split(",")
	var choice: int = 0
	if stores.size() > 1:
		choice = await host.ask("Which cart?", "", _names())
	if choice >= 0:
		await _visit(stores[choice], null)


func _visit(store: String, id: Variant) -> void:
	_is_opening = true
	host.noticed.emit("Opening %s" % StorePart.NAMES[store])
	var reply: Dictionary = await host.client.write("/store/visits", {"store": store, "id": id})
	_is_opening = false
	if reply["status"] == 202:
		host.make_way()
	else:
		host.say_why(reply)


static func _forget_old_pictures() -> void:
	DirAccess.make_dir_recursive_absolute(FOLDER)
	var now: float = Time.get_unix_time_from_system()
	for file: String in DirAccess.get_files_at(FOLDER):
		var path: String = FOLDER.path_join(file)
		if now - FileAccess.get_modified_time(path) > KEEP_SECONDS:
			DirAccess.remove_absolute(path)
