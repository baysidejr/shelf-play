@tool
class_name MediaThemeValidator
extends RefCounted
## Applies the same rules as `crates/theme-model/src/validate.rs`, in the same order.
## `fixtures/conformance/theme-cases.json` holds both to the same answers.

const DIRECTIONS: Array[String] = ["left", "right", "up", "down"]
const ENUM_CODES: Dictionary = {
	"action": "UNKNOWN_ACTION",
	"binding": "UNKNOWN_BINDING",
	"component": "UNKNOWN_COMPONENT",
}

var _issues: Array[Dictionary] = []
var _components: Dictionary = MediaThemeCatalog.DATA["components"]
var _enums: Dictionary = MediaThemeCatalog.DATA["enums"]
var _objects: Dictionary = MediaThemeCatalog.DATA["objects"]
var _id: RegEx = RegEx.create_from_string("\\A[a-z][a-z0-9-]{0,63}\\z")
var _color: RegEx = RegEx.create_from_string("\\A#[0-9A-Fa-f]{6}\\z")


## Returns one dictionary per problem, with `code`, `severity` and a JSON Pointer `path`.
## Reference checks run only once the document has the right shape.
static func validate(document: Variant) -> Array[Dictionary]:
	var check: MediaThemeValidator = MediaThemeValidator.new()
	check._object("theme", document, "")
	if check._issues.is_empty():
		var theme: Dictionary = document
		check._references(theme)
	return check._issues


func _error(code: String, path: String) -> void:
	_issues.append({"code": code, "severity": "error", "path": path})


func _object(object_name: String, value: Variant, path: String) -> void:
	if value is not Dictionary:
		_error("INVALID_VALUE", path)
		return
	var map: Dictionary = value
	var fields: Dictionary = _objects[object_name]
	var keys: Array = map.keys()
	keys.sort()
	for key: String in keys:
		if not fields.has(key):
			_error("UNKNOWN_PROPERTY", "%s/%s" % [path, key.replace("~", "~0").replace("/", "~1")])
	for key: String in fields:
		var field: Dictionary = fields[key]
		if map.has(key):
			_field(field, map[key], "%s/%s" % [path, key])
		elif field.get("required", false):
			_error("MISSING_PROPERTY", "%s/%s" % [path, key])
	if object_name == "node":
		_node_kind(fields, map, path)


func _node_kind(fields: Dictionary, map: Dictionary, path: String) -> void:
	var kind: Variant = map.get("kind")
	if not _allows("component", kind):
		return
	var requires: Array = _components[kind]["requires"]
	for key: String in requires:
		if not map.has(key):
			_error("MISSING_PROPERTY", "%s/%s" % [path, key])
	for key: String in fields:
		var field: Dictionary = fields[key]
		var kinds: Array = field.get("kinds", [])
		if map.has(key) and not kinds.is_empty() and not kinds.has(kind):
			_error("UNSUPPORTED_PROPERTY", "%s/%s" % [path, key])


func _field(field: Dictionary, value: Variant, path: String) -> void:
	var valid: bool = false
	match field["type"]:
		"const":
			valid = _is_constant(value, field["value"])
		"id":
			valid = value is String and _id.search(str(value)) != null
		"string":
			valid = value is String and _is_between(str(value).length(), field)
		"integer":
			valid = _is_integer(value) and _is_between(value, field)
		"boolean":
			valid = value is bool
		"color":
			valid = value is String and _color.search(str(value)) != null
		"rect":
			valid = _is_rect(value)
		"enum":
			var of: String = field["of"]
			if not _allows(of, value):
				_error(str(ENUM_CODES.get(of, "INVALID_VALUE")), path)
			return
		"object":
			_object(str(field["of"]), value, path)
			return
		"array":
			_array(field, value, path)
			return
	if not valid:
		_error("INVALID_VALUE", path)


func _array(field: Dictionary, value: Variant, path: String) -> void:
	if value is not Array:
		_error("INVALID_VALUE", path)
		return
	var items: Array = value
	if not _is_between(items.size(), field):
		_error("INVALID_VALUE", path)
	for index: int in items.size():
		_object(str(field["of"]), items[index], "%s/%d" % [path, index])


func _references(document: Dictionary) -> void:
	var screens: Array = document["screens"]
	_unique(screens, "/screens")
	if not screens.any(func(screen: Dictionary) -> bool: return screen["id"] == document["entry"]):
		_error("BAD_REFERENCE", "/entry")
	for index: int in screens.size():
		var screen: Dictionary = screens[index]
		_screen(screen, "/screens/%d" % index)


func _screen(screen: Dictionary, path: String) -> void:
	var before: int = _issues.size()
	var nodes: Array = screen["nodes"]
	var focusable: Dictionary[String, int] = {}
	for index: int in nodes.size():
		var node: Dictionary = nodes[index]
		var id: String = node["id"]
		if _components[node["kind"]]["focusable"] and not focusable.has(id):
			focusable[id] = index
	_unique(nodes, path + "/nodes")
	var initial: String = screen["initial"]
	if not focusable.has(initial):
		_error("BAD_REFERENCE", path + "/initial")
	for index: int in nodes.size():
		var node: Dictionary = nodes[index]
		var node_path: String = "%s/nodes/%d" % [path, index]
		_node(node, node_path)
		var nav: Dictionary = node.get("nav", {})
		for direction: String in DIRECTIONS:
			if nav.has(direction) and not focusable.has(nav[direction]):
				_error("BAD_REFERENCE", "%s/nav/%s" % [node_path, direction])
	if _issues.size() == before:
		_reachability(nodes, focusable, initial, path)


func _reachability(
	nodes: Array, focusable: Dictionary[String, int], initial: String, path: String
) -> void:
	var reached: Dictionary[String, bool] = {}
	var pending: Array[String] = [initial]
	while not pending.is_empty():
		var id: String = pending.pop_back()
		if reached.has(id):
			continue
		reached[id] = true
		var node: Dictionary = nodes[focusable[id]]
		var nav: Dictionary = node.get("nav", {})
		pending.append_array(nav.values())
	for id: String in focusable:
		if not reached.has(id):
			var node_path: String = "%s/nodes/%d" % [path, focusable[id]]
			_issues.append(
				{"code": "FOCUS_UNREACHABLE", "severity": "warning", "path": node_path}
			)


func _node(node: Dictionary, path: String) -> void:
	var rect: Array = node["rect"]
	var canvas: Array = _canvas()
	if rect[0] + rect[2] > canvas[0] or rect[1] + rect[3] > canvas[1]:
		_error("OUT_OF_BOUNDS", path + "/rect")
	var fields: Dictionary = _objects["node"]
	for key: String in fields:
		if not node.has(key):
			continue
		var field: Dictionary = fields[key]
		var binds: Array = field.get("requiresBind", [])
		var wrong_bind: bool = not binds.is_empty() and not binds.has(node.get("bind"))
		var excluded: bool = field.has("excludes") and node.has(field["excludes"])
		if wrong_bind or excluded:
			_error("UNSUPPORTED_PROPERTY", "%s/%s" % [path, key])


func _unique(items: Array, path: String) -> void:
	var seen: Dictionary[String, bool] = {}
	for index: int in items.size():
		var id: String = items[index]["id"]
		if seen.has(id):
			_error("DUPLICATE_ID", "%s/%d/id" % [path, index])
		seen[id] = true


func _allows(of: String, value: Variant) -> bool:
	if value is not String:
		return false
	if of == "component":
		return _components.has(value)
	var values: Array = _enums[of]
	return values.has(value)


func _canvas() -> Array:
	return _objects["theme"]["canvas"]["value"]


func _is_rect(value: Variant) -> bool:
	if value is not Array:
		return false
	var rect: Array = value
	if rect.size() != 4 or not rect.all(_is_integer):
		return false
	var canvas: Array = _canvas()
	for axis: int in 2:
		if rect[axis] < 0 or rect[axis] >= canvas[axis]:
			return false
		if rect[axis + 2] < 1 or rect[axis + 2] > canvas[axis]:
			return false
	return true


static func _is_between(number: float, field: Dictionary) -> bool:
	return number >= field["min"] and number <= field["max"]


## Godot reads every JSON number as a float.
static func _is_integer(value: Variant) -> bool:
	if value is int:
		return true
	if value is not float:
		return false
	var number: float = value
	return is_finite(number) and number == floorf(number)


static func _is_constant(value: Variant, expected: Variant) -> bool:
	if expected is Array:
		if value is not Array:
			return false
		var wanted: Array = expected
		var items: Array = value
		if items.size() != wanted.size():
			return false
		for index: int in items.size():
			if not _is_constant(items[index], wanted[index]):
				return false
		return true
	if expected is String:
		return value is String and value == expected
	return _is_integer(value) and value == expected
