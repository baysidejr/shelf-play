@tool
class_name MediaCards
extends RefCounted
## Every title on the shelves, kept in columns. One dictionary for each of 100,000 titles would take
## most of the memory that the TV app may use.

const PHYSICAL: Array[String] = ["disc", "cartridge"]

var _ids: PackedStringArray = []
var _titles: PackedStringArray = []
## Empty where there is none, as are the histories.
var _arts: PackedStringArray = []
var _histories: PackedStringArray = []
var _movies: PackedByteArray = []
var _available: PackedByteArray = []
## Where each title comes from, as an index into `_origins`. Few combinations exist.
var _origin_of: PackedByteArray = []
var _origins: Array[Array] = []
var _rows: Dictionary[String, int] = {}
var _shelves: Dictionary[String, PackedInt32Array] = {}


func _init(cards: Array = []) -> void:
	add(cards)


## Leaves out titles that are here already.
func add(cards: Array) -> void:
	_shelves.clear()
	for card: Dictionary in cards:
		var id: String = card["id"]
		if _rows.has(id):
			continue
		_rows[id] = _ids.size()
		_ids.append(id)
		_titles.append(card["title"])
		_arts.append(_text_or_empty(card["artId"]))
		_histories.append(_text_or_empty(card["historyId"]))
		_movies.append(int(card["kind"] == "movie"))
		_available.append(int(card["available"]))
		var origin: Array = card["providers"]
		var known: int = _origins.find(origin)
		if known < 0:
			known = _origins.size()
			_origins.append(origin)
		_origin_of.append(known)


func size() -> int:
	return _ids.size()


## -1 for a title that is not here.
func row_of(id: String) -> int:
	return _rows.get(id, -1)


func has(id: String) -> bool:
	return _rows.has(id)


func id_at(row: int) -> String:
	return _ids[row]


func is_game_at(row: int) -> bool:
	return _movies[row] == 0


func title_at(row: int) -> String:
	return _titles[row]


func art_at(row: int) -> String:
	return _arts[row]


func history_at(row: int) -> String:
	return _histories[row]


func is_available(row: int) -> bool:
	return _available[row] == 1


func providers_at(row: int) -> Array:
	return _origins[_origin_of[row]]


## The rows that a shelf shows, in order.
func shelf(movies: bool, filter: String) -> PackedInt32Array:
	var name_of: String = "%s/%s" % [movies, filter]
	if not _shelves.has(name_of):
		_shelves[name_of] = _find(int(movies), filter)
	return _shelves[name_of]


func _find(movies: int, filter: String) -> PackedInt32Array:
	var passes: PackedByteArray = []
	for origin: Array in _origins:
		passes.append(int(_passes(origin, filter)))
	var installed: bool = filter == "installed"
	var found: PackedInt32Array = []
	for row: int in _ids.size():
		if _movies[row] == movies and passes[_origin_of[row]] == 1:
			if not installed or _available[row] == 1:
				found.append(row)
	return found


static func _passes(origin: Array, filter: String) -> bool:
	match filter:
		"all", "installed":
			return true
		"physical":
			return PHYSICAL.any(func(name_of: String) -> bool: return origin.has(name_of))
	return origin.has(filter)


static func _text_or_empty(value: Variant) -> String:
	return "" if value == null else str(value)
