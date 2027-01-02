class_name LiveLibrary
extends Node
## Keeps a copy of the shelves for the theme. The details of a title are read once it is selected.

## The shelves, or something about the selected title, changed.
signal updated
signal _finished

const PAGE: int = 5000
## Enough to fill the first screen.
const FIRST_PAGE: int = 100
const CHANGED_SECONDS: float = 1.0
const RECENT: int = MediaLibraryView.PLAYED

var view: MediaLibraryView
## What a new theme starts with. It shares its parts with `view`.
var projection: Dictionary
## The drives that are cartridges or could become one, and what the disc drive holds.
var devices: Dictionary = {"disc": "empty", "cartridge": "empty", "drives": [], "discDrives": []}

## Whether all titles are here, and not only the ones for the first screen.
var is_complete: bool = false

## How far the installations are, for each title.
var progress: Dictionary[String, String] = {}

var _client: CoreClient
## Titles whose details were read, or are being read, since the shelves were.
var _asked: Dictionary[String, bool] = {}
var _reading: bool = false
var _again: bool = false


func _init(client: CoreClient) -> void:
	_client = client
	_fill(MediaCards.new(), [])


func size() -> int:
	var cards: MediaCards = projection["cards"]
	return cards.size()


## Reads what the first screen needs, and the title that `place` leads back to. `is_complete` says
## whether that was everything.
func start(place: Dictionary) -> void:
	var played: Dictionary = await _client.read("/recent")
	var found: Dictionary = await _client.read("/devices")
	if played["status"] != 200 or found["status"] != 200:
		return
	devices = found["body"]
	var cards: MediaCards = MediaCards.new()
	var complete: bool = true
	for kind: String in ["game", "movie"]:
		var page: Dictionary = await _client.read("/library?kind=%s&limit=%d" % [kind, FIRST_PAGE])
		if page["status"] != 200:
			return
		cards.add(page["body"]["cards"] as Array)
		complete = complete and page["body"]["next"] == null
	cards.add(played["body"] as Array)
	if not place.is_empty():
		var work: Dictionary = await _client.read("/works/" + str(place["workId"]))
		if work["status"] == 200:
			cards.add([work["body"]["card"]])
	_fill(cards, played["body"] as Array)
	is_complete = complete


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
		var cards: MediaCards = await _all_cards()
		var recent: Dictionary = await _client.read("/recent")
		var found: Dictionary = await _client.read("/devices")
		if cards == null or recent["status"] != 200 or found["status"] != 200:
			break
		devices = found["body"]
		_fill(cards, recent["body"])
		_asked.clear()
		is_complete = true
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
func _all_cards() -> MediaCards:
	var cards: MediaCards = MediaCards.new()
	var cursor: String = ""
	while true:
		var path: String = "/library?limit=%d" % PAGE
		var reply: Dictionary = await _client.read(path + cursor)
		if reply["status"] == 409:
			# The library changed halfway. A scan can change it many times, so this waits a little.
			await get_tree().create_timer(CHANGED_SECONDS).timeout
			cards = MediaCards.new()
			cursor = ""
			continue
		if reply["status"] != 200:
			return null
		await _client.beside(cards.add.bind(reply["body"]["cards"]))
		if reply["body"]["next"] == null:
			break
		cursor = "&cursor=" + str(reply["body"]["next"])
	return cards


func _fill(cards: MediaCards, played: Array) -> void:
	var recent: Array[String] = []
	for card: Dictionary in played:
		if card["kind"] == "game" and cards.has(str(card["id"])):
			recent.append(card["id"])
	# What can be played right now goes before the rest of an account.
	for filter: String in ["installed", "all"]:
		for row: int in cards.shelf(false, filter):
			if recent.size() >= RECENT:
				break
			if not recent.has(cards.id_at(row)):
				recent.append(cards.id_at(row))
	recent = recent.slice(0, RECENT)
	var selection: Variant = null
	if not recent.is_empty():
		selection = recent[0]
	elif cards.size() > 0:
		selection = cards.id_at(0)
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
	view.progress = progress
