class_name SettingsRow
extends RefCounted
## One line of a Settings page: what it is, how it is set now, and what Ok does.

var label: String
## How it is set now. Empty for something that only happens.
var value: String = ""
var hint: String = ""
var act: Callable
var is_switch: bool = false
var is_on: bool = false
## A Callable does not hold on to the page that it belongs to.
var _page: RefCounted


func _init(what: String, does: Callable, about: String = "", now: String = "") -> void:
	label = what
	act = does
	_page = does.get_object() as RefCounted
	hint = about
	value = now


## A row that turns something on or off.
static func switch(what: String, on: bool, does: Callable, about: String = "") -> SettingsRow:
	var row: SettingsRow = SettingsRow.new(what, does, about, "On" if on else "Off")
	row.is_switch = true
	row.is_on = on
	return row


func spoken_name() -> String:
	var parts: Array[String] = [label, value, hint]
	return ". ".join(parts.filter(func(part: String) -> bool: return not part.is_empty()))
