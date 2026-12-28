@tool
class_name MediaShelf
extends MediaItems
## Titles of the library. Makes an item only when it is asked for, because a shelf can be very long.

var _cards: MediaCards
## Always ascending, unless `_ordered` is false.
var _rows: PackedInt32Array
var _ordered: bool


func _init(cards: MediaCards, rows: PackedInt32Array, ordered: bool = true) -> void:
	_cards = cards
	_rows = rows
	_ordered = ordered


func size() -> int:
	return _rows.size()


func at(index: int) -> Dictionary:
	var row: int = _rows[index]
	var names: Array[String] = []
	for provider: String in _cards.providers_at(row):
		names.append(MediaLibraryView.PROVIDER_NAMES[provider])
	return {
		"key": _cards.id_at(row),
		"title": _cards.title_at(row),
		"subtitle": "" if _cards.is_available(row) else "Not installed",
		"badges": names,
		"art": _cards.art_at(row),
	}


func key(index: int) -> String:
	return _cards.id_at(_rows[index])


func find(wanted: String) -> int:
	var row: int = _cards.row_of(wanted)
	if not _ordered:
		return _rows.find(row)
	var index: int = _rows.bsearch(row)
	return index if index < _rows.size() and _rows[index] == row else -1
