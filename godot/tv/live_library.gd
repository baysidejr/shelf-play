class_name LiveLibrary
extends Node
## Keeps a copy of the shelves for the theme. The details of a title are read once it is selected.

## The shelves, or something about the selected title, changed.
signal updated
signal _finished

const PAGE: int = 100
const RECENT: int = 3

var view: MediaLibraryView
## What a new theme starts with. It shares its parts with `view`.
var projection: Dictionary
## The drives that are cartridges or could become one, and what the disc drive holds.
var devices: Dictionary = {"disc": "empty", "cartridge": "empty", "drives": [], "discDrives": []}

var _client: CoreClient
## Titles whose details were read, or are being read, since the shelves were.
var _asked: Dictionary[String, bool] = {}
var _reading: bool = false
var _again: bool = false


func _init(client: CoreClient) -> void:
	_client = client
	_fill([], [])


## Reads all shelves and drives. Calls that come in meanwhile lead to one more round, and wait for it.
func reload() -> void:
	if _reading:
		_again = true
		await _finished
		return
	_reading = true
	_again = true
	while _again:
		_again = false
		var cards: Variant = await _all_cards()
		var recent: Dictionary = await _client.read("/recent")
		var found: Dictionary = await _client.read("/devices")
		if cards == null or recent["status"] != 200 or found["status"] != 200:
			break
		devices = found["body"]
		_fill(cards, recent["body"])
		_asked.clear()
		updated.emit()
	_reading = false
	_finished.emit()


## Reads a title's details and history, unless they are up to date.
func look_at(work: String) -> void:
	if work.is_empty() or _asked.has(work):
		return
	_asked[work] = true
	await _read_details(work)


func read_again(work: String) -> void:
	await _read_details(work)


func _read_details(work: String) -> void:
	var target: Dictionary = projection
	var found: Dictionary = await _client.read("/works/" + work)
	var history: Dictionary = {}
	if found["status"] == 200 and not view.history_of(work).is_empty():
		var reply: Dictionary = await _client.read("/works/%s/history" % work)
		if reply["body"] is Dictionary and reply["status"] == 200:
			history = reply["body"]["view"]
			history["revision"] = int(reply["body"]["revision"])
	# The shelves can have been read again meanwhile, and then this is asked again too.
	if found["status"] == 200 and is_same(target, projection):
		view.add_details(work, found["body"]["detail"], history)
		updated.emit()


## `null` if the service stopped answering.
func _all_cards() -> Variant:
	var cards: Array = []
	var cursor: String = ""
	while true:
		var path: String = "/library?limit=%d" % PAGE
		var reply: Dictionary = await _client.read(path + cursor)
		if reply["status"] == 409:
			# The library changed halfway.
			cards = []
			cursor = ""
			continue
		if reply["status"] != 200:
			return null
		cards.append_array(reply["body"]["cards"])
		if reply["body"]["next"] == null:
			break
		cursor = "&cursor=" + str(reply["body"]["next"])
	return cards


func _fill(cards: Array, played: Array) -> void:
	var recent: Array[String] = []
	for card: Dictionary in played + cards:
		if recent.size() < RECENT and card["kind"] == "game" and not recent.has(card["id"]):
			recent.append(card["id"])
	var selection: Variant = null
	if not recent.is_empty():
		selection = recent[0]
	elif not cards.is_empty():
		selection = cards[0]["id"]
	projection = {
		"cards": cards,
		"recent": recent,
		"selection": selection,
		# The old ones do until the new ones are here, so that nothing on the screen flickers.
		"details": projection.get("details", {}),
		"histories": projection.get("histories", {}),
		"devices": {"disc": devices["disc"], "cartridge": devices["cartridge"]},
	}
	view = MediaLibraryView.new(projection)
