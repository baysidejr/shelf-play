@tool
class_name MediaLibraryView
extends RefCounted
## Resolves theme bindings against a display projection. Themes never see the projection itself.

const FILTERS: Dictionary[String, String] = {
	"all": "All", "installed": "Installed", "gog": "GOG", "steam": "Steam", "physical": "Physical"
}
const PROVIDER_NAMES: Dictionary[String, String] = {
	"gog": "GOG", "steam": "Steam", "disc": "Disc", "file": "Local file", "cartridge": "Cartridge"
}
const PHYSICAL: Array[String] = ["disc", "cartridge"]

var _cards: Array[Dictionary] = []
var _by_id: Dictionary[String, Dictionary] = {}
var _details: Dictionary
var _histories: Dictionary
var _events: Dictionary[String, Dictionary] = {}
var _recent: Array[String] = []
var _devices: Dictionary
var _selection: String


func _init(projection: Dictionary) -> void:
	_cards.assign(projection["cards"])
	for card: Dictionary in _cards:
		_by_id[card["id"]] = card
	_details = projection["details"]
	_histories = projection["histories"]
	for id: String in _histories:
		_add_history(id, _histories[id])
	_recent.assign(projection["recent"])
	_devices = projection["devices"]
	_selection = _text_or_empty(projection["selection"])


func initial_selection() -> String:
	return _selection


func is_empty() -> bool:
	return _cards.is_empty()


## Where this viewer left off in a game's history. Empty until they have opened an event.
func place_in(work: String) -> Dictionary:
	return _histories.get(history_of(work), {}).get("place", {})


## Studio can show a history for a game that the library does not have. Its card names no copies.
func has_work(work: String) -> bool:
	return _details.has(work) or (_by_id.has(work) and not _by_id[work]["providers"].is_empty())


func has_details(work: String) -> bool:
	return _details.has(work)


## Adds what a host reads only once somebody looks at a title. `history` is empty if there is none.
func add_details(work: String, detail: Dictionary, history: Dictionary) -> void:
	_details[work] = detail
	if not history.is_empty():
		_add_history(history_of(work), history)


func title_of(work: String) -> String:
	return _by_id[work]["title"] if _by_id.has(work) else ""


func art_of(work: String) -> String:
	return _text_or_empty(_by_id[work]["artId"]) if _by_id.has(work) else ""


## Wide artwork, or the cover if there is none.
func backdrop_of(work: String) -> String:
	var wide: String = "" if not has_details(work) else _text_or_empty(_details[work]["backdropId"])
	return art_of(work) if wide.is_empty() else wide


func history_of(work: String) -> String:
	return _text_or_empty(_by_id[work]["historyId"]) if _by_id.has(work) else ""


## The published revision of a game's history, or 0 for a sample or none.
func revision_of(work: String) -> int:
	return _histories.get(history_of(work), {}).get("revision", 0)


func next_after(work: String) -> String:
	return _text_or_empty(_details[work]["nextId"]) if _details.has(work) else ""


func can_play(work: String, edition_id: String) -> bool:
	var editions: Array = _details[work]["editions"] if _details.has(work) else []
	return editions.any(func(edition: Dictionary) -> bool:
		return edition["id"] == edition_id and edition["available"])


func event(id: String) -> Dictionary:
	return _events.get(id, {})


func chapter_of(work: String, event_id: String) -> String:
	for chapter: Dictionary in _chapters(work):
		var events: Array = chapter["events"]
		if events.any(func(item: Dictionary) -> bool: return item["id"] == event_id):
			return chapter["id"]
	return ""


func first_event(work: String, chapter_id: String = "") -> String:
	for chapter: Dictionary in _chapters(work):
		if chapter_id.is_empty() or chapter["id"] == chapter_id:
			return chapter["events"][0]["id"]
	return ""


## The ordered items behind a collection or gallery. Every item has a stable `key` and a `title`.
func items(bind: String, work: String, event_id: String, filter: String = "all") -> Array[Dictionary]:
	var found: Array[Dictionary] = []
	match bind:
		"library.recent":
			for id: String in _recent:
				found.append(_work_item(_by_id[id]))
		"library.games", "library.movies":
			var kind: String = "game" if bind == "library.games" else "movie"
			for card: Dictionary in _cards:
				if card["kind"] == kind and _passes(card, filter):
					found.append(_work_item(card))
		"history.highlights":
			var history: Dictionary = _histories.get(history_of(work), {})
			for highlight: Dictionary in history.get("highlights", []):
				found.append(_event_item(str(highlight["eventId"]), highlight))
		"history.chapters":
			for chapter: Dictionary in _chapters(work):
				var events: Array = chapter["events"]
				var count: String = "1 event" if events.size() == 1 else "%d events" % events.size()
				found.append({"key": chapter["id"], "title": chapter["title"], "subtitle": count})
		"history.events":
			for chapter: Dictionary in _chapters(work):
				for item: Dictionary in chapter["events"]:
					found.append(_event_item(str(item["id"]), item))
		"event.artifacts":
			for artifact: Dictionary in event(event_id).get("artifacts", []):
				found.append({"key": artifact["id"], "title": artifact["caption"], "subtitle": "",
					"art": artifact["assetId"]})
	return found


## The text behind a text, button or reader node.
func text(bind: String, work: String, event_id: String) -> String:
	match bind:
		"selection.title":
			return title_of(work) if not work.is_empty() else "Your library is empty"
		"selection.summary":
			return _text_or_empty(_details[work]["summary"]) if _details.has(work) else ""
		"selection.story":
			return _story_line(work)
		"selection.next":
			var next: String = next_after(work)
			return title_of(next) if not next.is_empty() else "Browse the library"
		"device.disc":
			return _device_line("disc", "Insert a disc")
		"device.cartridge":
			return _device_line("cartridge", "Insert a cartridge")
		"history.title":
			var history: Dictionary = _histories.get(history_of(work), {})
			return history.get("title", "No history yet")
		"event.title":
			return event(event_id).get("title", "No event selected")
		"event.body":
			return _event_text(event(event_id))
	return ""


func _add_history(id: String, history: Dictionary) -> void:
	_histories[id] = history
	for chapter: Dictionary in history["chapters"]:
		for item: Dictionary in chapter["events"]:
			_events[item["id"]] = item


func _chapters(work: String) -> Array:
	var history: Dictionary = _histories.get(history_of(work), {})
	return history.get("chapters", [])


func _passes(card: Dictionary, filter: String) -> bool:
	var providers: Array = card["providers"]
	match filter:
		"all":
			return true
		"installed":
			return card["available"]
		"physical":
			return PHYSICAL.any(func(name: String) -> bool: return providers.has(name))
	return providers.has(filter)


func _work_item(card: Dictionary) -> Dictionary:
	var names: Array[String] = []
	for provider: String in card["providers"]:
		names.append(PROVIDER_NAMES[provider])
	return {
		"key": card["id"],
		"title": card["title"],
		"subtitle": "" if card["available"] else "Not installed",
		"badges": names,
		"art": _text_or_empty(card["artId"]),
	}


static func _event_item(key: String, source: Dictionary) -> Dictionary:
	return {"key": key, "title": source["title"], "subtitle": source["displayDate"]}


func _story_line(work: String) -> String:
	var history: Dictionary = _histories.get(history_of(work), {})
	if history.is_empty():
		return "No history yet"
	var place: Dictionary = place_in(work)
	if place.is_empty():
		return "%d events • %s" % [history["eventCount"], history["title"]]
	return "%d of %d read • %s" % [place["read"], history["eventCount"], history["title"]]


func _device_line(device: String, empty: String) -> String:
	match _devices[device]:
		"ready":
			return "Ready"
		"needs-review":
			return "Needs your approval"
	return empty


static func _event_text(source: Dictionary) -> String:
	if source.is_empty():
		return "Nothing to read yet."
	var parts: Array[String] = [source["displayDate"], source["summary"], source["body"]]
	var labels: Array[String] = []
	for evidence: Dictionary in source["sources"]:
		labels.append("• " + str(evidence["label"]))
	parts.append("Sources\n" + "\n".join(labels))
	return "\n\n".join(parts)


static func _text_or_empty(value: Variant) -> String:
	return "" if value == null else str(value)
