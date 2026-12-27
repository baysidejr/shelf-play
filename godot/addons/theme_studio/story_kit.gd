@tool
class_name StoryKit
extends RefCounted
## Starting points, dates and wording for game histories.

const MONTHS: Array[String] = [
	"January", "February", "March", "April", "May", "June", "July", "August", "September",
	"October", "November", "December",
]
const CATEGORIES: Array[String] = [
	"development", "announcement", "release", "platform_release", "preservation",
	"drm_free_milestone", "remaster", "expansion", "patch", "community", "trailer", "award",
	"cancellation", "other",
]
const UNKNOWN_DATE: String = "Date unknown"
## Problem messages start with a code that only programs need.
const CODE: String = "^[A-Z_]+: "


## Becomes a valid history once it has a game, an introduction and an event.
static func blank_history(id: String) -> Dictionary:
	return {
		"schemaVersion": 1,
		"id": id,
		"workId": "",
		"title": id.capitalize(),
		"introduction": "",
		"chapters": [blank_chapter("chapter")],
	}


static func blank_chapter(id: String) -> Dictionary:
	return {"id": id, "title": "New chapter", "events": []}


static func blank_event(id: String) -> Dictionary:
	return {
		"id": id,
		"title": "New event",
		"date": null,
		"precision": "unknown",
		"displayDate": UNKNOWN_DATE,
		"approximate": false,
		"category": "other",
		"featured": false,
		"summary": "",
		"body": "",
		"sources": [{"label": "", "url": "https://"}],
		"artifacts": [],
	}


static func blank_artifact(id: String, asset: String) -> Dictionary:
	return {
		"id": id, "kind": "image", "assetId": asset, "caption": "", "alt": "", "credit": "",
		"rights": "",
	}


## How precise a date like `1994`, `1994-07` or `1994-07-16` is.
static func precision_of(date: String) -> String:
	if date.is_empty():
		return "unknown"
	return {4: "year", 7: "month"}.get(date.length(), "day")


## The date as the TV shows it, unless the author words it differently.
static func display_date(date: String) -> String:
	if date.is_empty():
		return UNKNOWN_DATE
	var parts: PackedStringArray = date.split("-")
	if parts.size() < 2 or not parts[1].to_int() in range(1, 13):
		return date
	var month: String = MONTHS[parts[1].to_int() - 1]
	if parts.size() == 2:
		return "%s %s" % [month, parts[0]]
	return "%s %d, %s" % [month, parts[2].to_int(), parts[0]]


static func event_ids(document: Dictionary) -> Array[String]:
	var ids: Array[String] = []
	for chapter: Dictionary in document["chapters"]:
		ids.append_array(StudioMerge.ids(chapter["events"]))
	return ids


## A problem in words, with the chapter and event it is about. The document may still be a file
## that does not hold a history.
static func explain(issue: Dictionary, document: Variant) -> Dictionary:
	var result: Dictionary = {"chapter": "", "event": ""}
	var subject: String = "The history"
	var at: Variant = document
	var parts: PackedStringArray = str(issue["path"]).split("/", false)
	for index: int in parts.size():
		if at is Dictionary:
			at = at.get(parts[index])
		elif at is Array and parts[index].is_valid_int() and parts[index].to_int() < at.size():
			at = at[parts[index].to_int()]
		else:
			at = null
		if at is Dictionary and index in [1, 3] and parts[index - 1] in ["chapters", "events"]:
			result["chapter" if index == 1 else "event"] = str(at.get("id", ""))
			subject = str(at.get("title", parts[index]))
	var field: Array[String] = []
	for part: String in parts.slice(4 if parts.size() > 3 else 2 if parts.size() > 1 else 0):
		field.append(str(part.to_int() + 1) if part.is_valid_int() else StudioKit.words(part))
	if not field.is_empty():
		subject += ", " + " ".join(field).to_lower()
	var message: String = RegEx.create_from_string(CODE).sub(str(issue["message"]), "")
	if at is String and at.is_empty():
		message = "This needs a value."
	elif at is Array and at.is_empty():
		message = "This needs at least one."
	result["text"] = "%s: %s" % [subject, message]
	return result


## One line of a comparison: what changed, and both values in words.
static func describe(change: Dictionary) -> Dictionary:
	var path: String = change["path"]
	var item: String = path.get_slice("@", 0).trim_suffix("/")
	var what: String = item if not item.is_empty() else "History"
	if path.contains("@"):
		what += ": " + StudioKit.words(path.get_slice("@", 1).replace("/", " "))
	return {"what": what, "before": _value(change["before"]), "after": _value(change["after"])}


static func _value(value: Variant) -> String:
	if value == null:
		return "None"
	if value is bool:
		return "Yes" if value else "No"
	if value is Dictionary:
		return str(value.get("title", value.get("caption", value.get("label", "Changed"))))
	if value is Array:
		var items: Array = value
		return ", ".join(items.map(_value)) if not items.is_empty() else "None"
	return str(value)
