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

const RATED_BY: Dictionary[String, String] = {
	"gog": "on GOG", "steam": "on Steam", "igdb": "from critics", "thegamesdb": "on TheGamesDB"
}

## What the clock says on a sample, so that two pictures of it are the same.
var sample_time: String = ""

## Stores that install a game on this computer.
const INSTALLERS: Array[String] = ["gog", "steam"]

## How far the installation of a title is, such as "Installing, 41%".
var progress: Dictionary[String, String] = {}

const RECENT: int = 3
const PLAYED: int = 12

var _cards: MediaCards
var _details: Dictionary
var _histories: Dictionary
var _events: Dictionary[String, Dictionary] = {}
var _recent: Array[String] = []
var _devices: Dictionary
var _selection: String


## `cards` in the projection is a list, or the `MediaCards` that several views share.
func _init(projection: Dictionary) -> void:
	var cards: Variant = projection["cards"]
	_cards = cards if cards is MediaCards else MediaCards.new(cards as Array)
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
	return _cards.size() == 0


## Where this viewer left off in a game's history. Empty until they have opened an event.
func place_in(work: String) -> Dictionary:
	return _histories.get(history_of(work), {}).get("place", {})


## Studio can show a history for a game that the library does not have. Its card names no copies.
func has_work(work: String) -> bool:
	var row: int = _cards.row_of(work)
	return _details.has(work) or (row >= 0 and not _cards.providers_at(row).is_empty())


func has_details(work: String) -> bool:
	return _details.has(work)


## Adds what a host reads only once somebody looks at a title. `history` is empty if there is none.
func add_details(work: String, detail: Dictionary, history: Dictionary) -> void:
	_details[work] = detail
	if not history.is_empty():
		_add_history(history_of(work), history)


func is_game(work: String) -> bool:
	return _cards.has(work) and _cards.is_game_at(_cards.row_of(work))


## A game that the viewer has in a store, and not on this computer.
func can_install(work: String) -> bool:
	var row: int = _cards.row_of(work)
	return row >= 0 and _cards.is_game_at(row) and not _cards.is_available(row) \
		and _cards.providers_at(row).any(func(name_of: String) -> bool: return name_of in INSTALLERS)


## Every game: ID to title.
func games() -> Dictionary[String, String]:
	var found: Dictionary[String, String] = {}
	for row: int in _cards.shelf(false, "all"):
		found[_cards.id_at(row)] = _cards.title_at(row)
	return found


## ID to label. Empty for a title whose details were not read.
func editions_of(work: String) -> Dictionary[String, String]:
	var found: Dictionary[String, String] = {}
	for edition: Dictionary in _details[work]["editions"] if _details.has(work) else []:
		found[edition["id"]] = edition["label"]
	return found


func title_of(work: String) -> String:
	return _cards.title_at(_cards.row_of(work)) if _cards.has(work) else ""


func art_of(work: String) -> String:
	return _cards.art_at(_cards.row_of(work)) if _cards.has(work) else ""


## What stores and other collections say about a title. Empty if nobody did.
func about(work: String) -> Dictionary:
	return _details[work].get("about", {}) if _details.has(work) else {}


## Such as "1994 • 86% on GOG • Revolution Software • Adventure, Sci-fi".
static func facts_line(facts: Dictionary) -> String:
	var parts: Array[String] = []
	if facts.has("year"):
		parts.append(str(int(facts["year"])))
	var ratings: Array[String] = []
	for rating: Dictionary in facts.get("ratings", []):
		ratings.append("%d%% %s" % [rating["percent"], RATED_BY[rating["origin"]]])
	if not ratings.is_empty():
		parts.append(", ".join(ratings))
	var makers: Array = facts.get("developers", [])
	if not makers.is_empty():
		parts.append(str(makers[0]))
	var genres: Array = facts.get("genres", [])
	if not genres.is_empty():
		parts.append(", ".join(genres))
	return " • ".join(parts)


## Wide artwork, or the cover if there is none.
func backdrop_of(work: String) -> String:
	var wide: String = "" if not has_details(work) else _text_or_empty(_details[work]["backdropId"])
	return art_of(work) if wide.is_empty() else wide


func history_of(work: String) -> String:
	return _cards.history_at(_cards.row_of(work)) if _cards.has(work) else ""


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


## The picture that this computer found for an event, as `assetId` and `credit`. Empty if there is none.
func found_picture(work: String, event_id: String) -> Dictionary:
	return _histories.get(history_of(work), {}).get("pictures", {}).get(event_id, {})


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


## The events of a history in order, each as `event` with its `chapter`, counted from 0, and the
## `chapterTitle`.
func stops(work: String) -> Array[Dictionary]:
	var found: Array[Dictionary] = []
	var chapters: Array = _chapters(work)
	for index: int in chapters.size():
		for item: Dictionary in chapters[index]["events"]:
			found.append({"event": item, "chapter": index, "chapterTitle": chapters[index]["title"]})
	return found


## What a collection or gallery shows.
func items(bind: String, work: String, event_id: String, filter: String = "all") -> MediaItems:
	var found: Array[Dictionary] = []
	match bind:
		"library.recent", "library.played":
			var rows: PackedInt32Array = []
			for id: String in _recent.slice(0, RECENT if bind == "library.recent" else PLAYED):
				rows.append(_cards.row_of(id))
			return MediaShelf.new(_cards, rows, false, progress)
		"library.games", "library.movies":
			return MediaShelf.new(_cards, _cards.shelf(bind == "library.movies", filter), true, progress)
		"history.highlights":
			var history: Dictionary = _histories.get(history_of(work), {})
			for highlight: Dictionary in history.get("highlights", []):
				var id: String = highlight["eventId"]
				found.append(_event_item(id, highlight.merged(event(id))))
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
			var picture: Dictionary = found_picture(work, event_id)
			if not picture.is_empty():
				found.append({"key": "found-picture", "title": picture["credit"], "subtitle": "",
					"art": picture["assetId"]})
	return MediaItems.new(found)


## The text behind a text, button or reader node.
func text(bind: String, work: String, event_id: String) -> String:
	match bind:
		"selection.title":
			return title_of(work) if not work.is_empty() else "Your library is empty"
		"selection.summary":
			return _text_or_empty(_details[work]["summary"]) if _details.has(work) else ""
		"selection.facts":
			return facts_line(about(work))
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
		"clock.time":
			return _clock_line() if sample_time.is_empty() else sample_time
	return ""


## The parts of a long text, each as `text` and `role`, which is `note`, `lead` or `body`.
func passages(bind: String, work: String, event_id: String) -> Array[Dictionary]:
	var source: Dictionary = event(event_id)
	if bind != "event.body" or source.is_empty():
		return [{"role": "body", "text": text(bind, work, event_id)}]
	return [
		{"role": "note", "text": source["displayDate"]},
		{"role": "lead", "text": source["summary"]},
		{"role": "body", "text": source["body"]},
		{"role": "note", "text": _sources_text(source)},
	]


func _add_history(id: String, history: Dictionary) -> void:
	_histories[id] = history
	for chapter: Dictionary in history["chapters"]:
		for item: Dictionary in chapter["events"]:
			_events[item["id"]] = item


func _chapters(work: String) -> Array:
	var history: Dictionary = _histories.get(history_of(work), {})
	return history.get("chapters", [])


static func _event_item(key: String, source: Dictionary) -> Dictionary:
	return {"key": key, "title": source["title"], "subtitle": source["displayDate"],
		"summary": _text_or_empty(source.get("summary"))}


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
	return "\n\n".join([source["displayDate"], source["summary"], source["body"], _sources_text(source)])


static func _sources_text(source: Dictionary) -> String:
	var lines: Array[String] = ["Sources"]
	for evidence: Dictionary in source["sources"]:
		lines.append("• " + str(evidence["label"]))
	return "\n".join(lines)


## The time the way this app writes every time, such as "8:30 PM".
static func _clock_line() -> String:
	var now: Dictionary = Time.get_time_dict_from_system()
	var hour: int = now["hour"]
	var minute: int = now["minute"]
	return "%d:%02d %s" % [(hour + 11) % 12 + 1, minute, "AM" if hour < 12 else "PM"]


static func _text_or_empty(value: Variant) -> String:
	return "" if value == null else str(value)
