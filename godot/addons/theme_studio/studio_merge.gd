@tool
class_name StudioMerge
extends RefCounted
## Combines two sets of edits to the same theme or history, and turns an edit into the smallest batch.

const LISTS: Array[String] = ["screens", "nodes", "chapters", "events"]
const MAX_CHANGES: int = 64

## Paths that both sides changed differently, such as `home/play/@rect`.
var conflicts: Array[String] = []

var _prefer_mine: bool


## Applies both sides' changes since `base`. Where they disagree, one side wins.
func merge(
	base: Dictionary, mine: Dictionary, theirs: Dictionary, prefer_mine: bool = true
) -> Dictionary:
	conflicts = []
	_prefer_mine = prefer_mine
	return _merge_maps(base, mine, theirs, "")


func _merge_maps(
	base: Dictionary, mine: Dictionary, theirs: Dictionary, path: String
) -> Dictionary:
	var result: Dictionary = {}
	var keys: Array = theirs.keys()
	for key: String in mine:
		if not keys.has(key):
			keys.append(key)
	for key: String in keys:
		if key in LISTS:
			result[key] = _merge_lists(
				_list(base, key), _list(mine, key), _list(theirs, key), path
			)
			continue
		var value: Variant = _merge_value(
			base.get(key), mine.get(key), theirs.get(key), "%s@%s" % [path, key]
		)
		if value != null:
			result[key] = value
	return result


## `null` stands for something that is not there.
func _merge_value(base: Variant, mine: Variant, theirs: Variant, path: String) -> Variant:
	if mine == theirs or theirs == base:
		return mine
	if mine == base:
		return theirs
	if mine is Dictionary and theirs is Dictionary:
		var before: Dictionary = base if base is Dictionary else {}
		var mine_map: Dictionary = mine
		var their_map: Dictionary = theirs
		return _merge_maps(before, mine_map, their_map, path + "/")
	conflicts.append(path)
	return mine if _prefer_mine else theirs


func _merge_lists(base: Array, mine: Array, theirs: Array, parent: String) -> Array:
	var mine_moved: bool = _shared_order(base, mine) != _shared_order(mine, base)
	var order: Array[String] = ids(mine if mine_moved else theirs)
	for id: String in ids(theirs if mine_moved else mine):
		if not order.has(id):
			order.append(id)
	var result: Array = []
	for id: String in order:
		var before: Variant = find(base, id)
		var my_item: Variant = find(mine, id)
		var their_item: Variant = find(theirs, id)
		var item: Variant
		if my_item is Dictionary and their_item is Dictionary:
			var old: Dictionary = before if before is Dictionary else {}
			var my_map: Dictionary = my_item
			var their_map: Dictionary = their_item
			item = _merge_maps(old, my_map, their_map, "%s%s/" % [parent, id])
		else:
			item = _merge_value(before, my_item, their_item, parent + id)
		if item != null:
			result.append(item)
	return result


## The changes that turn `before` into `after`. An empty `before` means a new document.
static func batch(before: Dictionary, after: Dictionary) -> Array[Dictionary]:
	var whole: Array[Dictionary] = [{"op": "set_document", "document": after}]
	# A history has no op for each kind of edit, and the service works out what changed.
	if before.is_empty() or after.has("chapters") or _without(before, "screens") != _without(after, "screens"):
		return whole
	var old_screens: Array = before["screens"]
	var new_screens: Array = after["screens"]
	if ids(new_screens).slice(0, old_screens.size()) != ids(old_screens):
		return whole
	var changes: Array[Dictionary] = []
	for screen: Dictionary in new_screens:
		var old: Variant = find(old_screens, str(screen["id"]))
		if old == screen:
			continue
		if old is Dictionary:
			var old_screen: Dictionary = old
			changes.append_array(_screen_changes(old_screen, screen))
		else:
			changes.append({"op": "put_screen", "screen": screen})
	return changes if changes.size() <= MAX_CHANGES else whole


static func _screen_changes(before: Dictionary, after: Dictionary) -> Array[Dictionary]:
	var whole: Array[Dictionary] = [{"op": "put_screen", "screen": after}]
	if _without(before, "nodes") != _without(after, "nodes"):
		return whole
	var old_nodes: Array = before["nodes"]
	var new_nodes: Array = after["nodes"]
	var kept: Array[String] = _shared_order(old_nodes, new_nodes)
	if ids(new_nodes).slice(0, kept.size()) != kept:
		return whole
	var changes: Array[Dictionary] = []
	for node: Dictionary in old_nodes:
		if find(new_nodes, str(node["id"])) == null:
			changes.append(
				{"op": "remove_node", "screenId": after["id"], "nodeId": node["id"]}
			)
	for node: Dictionary in new_nodes:
		if find(old_nodes, str(node["id"])) != node:
			changes.append({"op": "put_node", "screenId": after["id"], "node": node})
	return changes


static func ids(items: Array) -> Array[String]:
	var found: Array[String] = []
	for item: Dictionary in items:
		found.append(item["id"])
	return found


static func find(items: Array, id: String) -> Variant:
	for item: Dictionary in items:
		if item["id"] == id:
			return item
	return null


static func _shared_order(items: Array, others: Array) -> Array[String]:
	var other_ids: Array[String] = ids(others)
	return ids(items).filter(func(id: String) -> bool: return other_ids.has(id))


static func _list(map: Dictionary, key: String) -> Array:
	return map.get(key, [])


static func _without(map: Dictionary, key: String) -> Dictionary:
	var copy: Dictionary = map.duplicate()
	copy.erase(key)
	return copy
