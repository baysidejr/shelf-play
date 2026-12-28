@tool
class_name MediaItems
extends RefCounted
## The ordered items behind a collection, gallery or menu. Every item has a stable `key` and a `title`.

var _items: Array[Dictionary]


func _init(items: Array[Dictionary] = []) -> void:
	_items = items


func size() -> int:
	return _items.size()


func is_empty() -> bool:
	return size() == 0


func at(index: int) -> Dictionary:
	return _items[index]


func key(index: int) -> String:
	return _items[index]["key"]


## -1 for an item that is not here.
func find(wanted: String) -> int:
	return _items.find_custom(func(item: Dictionary) -> bool: return item["key"] == wanted)
