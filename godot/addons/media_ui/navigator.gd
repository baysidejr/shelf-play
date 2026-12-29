@tool
class_name MediaNavigator
extends RefCounted
## Moves focus and routes through a theme. It draws nothing, so a trace needs no renderer.
##
## Screens are opened by ID: `home`, `games`, `movies`, `details`, `history` and `event`. The host
## handles every other destination. Nothing here starts a game: `press` returns requests instead.

const DIRECTIONS: Array[String] = ["left", "right", "up", "down"]
const NEEDS_WORK: Array[String] = ["launch_selection", "open_details", "open_sources"]

var library: MediaLibraryView
var screen: String
var focus: String
var work: String
var event: String
## True while focus is on the filter row above a collection.
var in_filters: bool = false
## Pages of overflowing text per reader node, set by whatever lays the text out.
var reader_pages: Dictionary[String, int] = {}

var _theme: Dictionary
var _nodes: Dictionary[String, Dictionary] = {}
var _keys: Dictionary[String, String] = {}
var _filters: Dictionary[String, String] = {}
var _pages: Dictionary[String, int] = {}
var _last_read: Dictionary[String, String] = {}
var _stack: Array[Dictionary] = []
var _requests: Array[Dictionary] = []


## The name of the theme.
func title() -> String:
	return _theme["title"]


func _init(theme: Dictionary, view: MediaLibraryView) -> void:
	_theme = theme
	library = view
	work = view.initial_selection()
	_show_screen(str(theme["entry"]))


## Starts on another screen, as if the viewer had opened it from the entry screen.
func start_on(id: String, event_id: String = "") -> void:
	if id == screen:
		return
	event = library.first_event(work) if event_id.is_empty() else event_id
	_open(id)


## Applies one remote key and returns the requests it made, oldest first.
func press(input: String) -> Array[Dictionary]:
	_requests = []
	if input in DIRECTIONS:
		_move(input)
	else:
		match input:
			"ok":
				_activate()
			"back":
				_back()
			"home":
				_open(str(_theme["entry"]))
			"play":
				_play()
			_:
				_request(input)
	return _requests


## Whether a control shows a whole history as one line. Up and Down then change the chapter.
static func is_timeline(target: Dictionary) -> bool:
	return target.get("preset") == "timeline" and target.get("bind") == "history.events"


func node(id: String) -> Dictionary:
	return _nodes.get(id, {})


func screen_nodes() -> Array[Dictionary]:
	var nodes: Array[Dictionary] = []
	nodes.assign(_nodes.values())
	return nodes


## What the main keys do now, as pairs of a key and a word.
func hints() -> Array[Array]:
	var found: Array[Array] = []
	var target: Dictionary = node(focus)
	var word: String = "Open"
	match str(target.get("action", "")):
		"launch_selection", "play_event":
			word = "Play"
		"select_chapter":
			word = "Choose"
	if in_filters:
		word = "Done"
	if is_timeline(target):
		if not key_of(focus).is_empty():
			found.append_array([["ok", "Read more"], ["chapter", "Chapter"]])
	elif target.get("kind") != "reader":
		found.append(["ok", word])
	if not work.is_empty() and str(target.get("action", "")) != "launch_selection":
		found.append(["play", "Play"])
	if not _stack.is_empty():
		found.append(["back", "Back"])
	found.append(["menu", "Settings"])
	return found


func filter_of(id: String) -> String:
	return _filters.get(_slot(id), "all")


func page_of(id: String) -> int:
	return mini(_pages.get(_slot(id), 0), reader_pages.get(id, 0))


func items_of(id: String) -> MediaItems:
	var target: Dictionary = node(id)
	if target.get("kind") == "navigation":
		var found: Array[Dictionary] = []
		for item: Dictionary in target["items"]:
			found.append({"key": item["destination"], "title": item["label"]})
		return MediaItems.new(found)
	return library.items(str(target.get("bind", "")), work, event, filter_of(id))


## The remembered item in a list control, or an empty string for any other control.
func key_of(id: String) -> String:
	return _current(id, _list(id))


func _current(id: String, items: MediaItems) -> String:
	if items.is_empty():
		return ""
	var target: Dictionary = node(id)
	var key: String = _keys.get(_slot(id), "")
	if target.get("bind") == "history.events":
		key = event
	elif target.get("updateSelection", false):
		key = work
	elif key.is_empty() and target.get("bind") == "history.chapters":
		key = library.chapter_of(work, event)
	elif key.is_empty() and target["kind"] == "navigation":
		key = screen
	return key if items.find(key) >= 0 else items.key(0)


## What activating the focused control would act on.
func focused_key() -> String:
	return filter_of(focus) if in_filters else key_of(focus)


func is_disabled(id: String) -> bool:
	var target: Dictionary = node(id)
	if target.get("kind") == "gallery":
		return items_of(id).is_empty()
	if target.get("kind") != "button":
		return false
	var action: String = target["action"]
	if action in NEEDS_WORK:
		return work.is_empty()
	if action == "open_event":
		return event.is_empty()
	if action == "play_event":
		return not _can_play_event()
	return false


## Goes on with a library that changed. Keeps the place, unless what it showed is gone.
func use_library(view: MediaLibraryView) -> void:
	library = view
	_settle()


## Goes back to an `anchor`, possibly of another theme. Falls back to Details, then to the entry.
func return_to(place: Dictionary) -> void:
	var target: String = place.get("workId", "")
	if library.title_of(target).is_empty():
		return
	var route: String = place["route"]
	if not _has_screen(route):
		route = "details" if _has_screen("details") else str(_theme["entry"])
	work = target
	event = place.get("eventId", "")
	if route != screen:
		_push(route)
	var role: String = place["role"]
	if _nodes.has(role) and _nodes[role].has("nav") and not is_disabled(role):
		_focus_on(role)
	_settle()


## Moves off anything that is not there any more.
func _settle() -> void:
	if library.title_of(work).is_empty():
		work = library.initial_selection()
	if library.event(event).is_empty():
		var place: Dictionary = library.place_in(work)
		event = place.get("eventId", library.first_event(work))
	if is_disabled(focus):
		_focus_on(_first_enabled(str(_screen(screen)["initial"])))


## Where to come back to, by content rather than position.
func anchor() -> Dictionary:
	var place: Dictionary = {"route": screen, "role": focus, "workId": work}
	var history: String = library.history_of(work)
	if screen in ["history", "event"] and not history.is_empty():
		place["historyId"] = history
		place["eventId"] = event
	return place


func _move(direction: String) -> void:
	if _move_inside(direction):
		return
	var target: String = _neighbor(focus, direction)
	var seen: Dictionary[String, bool] = {focus: true}
	while not target.is_empty() and is_disabled(target) and not seen.has(target):
		seen[target] = true
		target = _neighbor(target, direction)
	if not target.is_empty() and not seen.has(target):
		_focus_on(target)
		in_filters = direction == "down" and _has_filters(target)


func _move_inside(direction: String) -> bool:
	var target: Dictionary = node(focus)
	var step: int = 1 if direction in ["right", "down"] else -1
	var sideways: bool = direction in ["left", "right"]
	if target["kind"] == "reader":
		var page: int = page_of(focus) + step
		if sideways or page < 0 or page > reader_pages.get(focus, 0):
			return false
		_pages[_slot(focus)] = page
		return true
	if in_filters:
		return _move_in_filters(direction, step, sideways)
	if is_timeline(target) and not sideways:
		return _move_to_chapter(step)
	var items: MediaItems = _list(focus)
	var in_a_row: bool = target.get("flow", "grid") == "row" or is_timeline(target)
	var columns: int = maxi(items.size(), 1)
	if not in_a_row:
		columns = target.get("columns", columns)
	var index: int = items.find(_current(focus, items))
	@warning_ignore("integer_division")
	var row: int = index / columns
	if sideways:
		var next: int = index + step
		@warning_ignore("integer_division")
		if index < 0 or next < 0 or next >= items.size() or next / columns != row:
			return false
		_remember(items.key(next))
		return true
	if direction == "up" and row <= 0 and _has_filters(focus):
		in_filters = true
		return true
	@warning_ignore("integer_division")
	var last_row: int = (items.size() - 1) / columns
	if index < 0 or row + step < 0 or row + step > last_row:
		return false
	_remember(items.key(mini(index + step * columns, items.size() - 1)))
	return true


## Down goes to the next chapter. Up goes to the start of this one first, and then to the one before.
func _move_to_chapter(step: int) -> bool:
	var starts: Array[String] = []
	var chapters: MediaItems = library.items("history.chapters", work, event)
	for index: int in chapters.size():
		starts.append(library.first_event(work, chapters.key(index)))
	var here: int = starts.find(library.first_event(work, library.chapter_of(work, event)))
	var next: int = here if step < 0 and here >= 0 and starts[here] != event else here + step
	if here < 0 or next < 0 or next >= starts.size():
		return false
	_remember(starts[next])
	return true


func _move_in_filters(direction: String, step: int, sideways: bool) -> bool:
	if direction == "down":
		_focus_on(focus)
		return true
	if not sideways:
		return false
	var names: Array[String] = MediaLibraryView.FILTERS.keys()
	var next: int = names.find(filter_of(focus)) + step
	if next >= 0 and next < names.size():
		_filters[_slot(focus)] = names[next]
	return true


func _activate() -> void:
	if in_filters:
		_focus_on(focus)
		return
	var target: Dictionary = node(focus)
	var key: String = key_of(focus)
	if target["kind"] == "navigation":
		_open(key)
		return
	if target["kind"] == "collection" and key.is_empty():
		if library.is_empty():
			_request("add_sources")
		return
	var action: String = target.get("action", "")
	match action:
		"":
			pass
		"launch_selection":
			_launch(action, work)
		"play_event":
			_launch_event(action)
		"open_details":
			if _is_work_list(target):
				work = key
			_push("details")
		"open_next":
			var next: String = library.next_after(work)
			if next.is_empty():
				_push("games")
			else:
				# Back returns to the work that was selected before.
				_push("details", next)
		"open_history":
			_open_history()
		"open_event":
			var opened: String = event if key.is_empty() else key
			_last_read[library.history_of(work)] = opened
			_push("event", work, opened)
		"select_chapter":
			_select_chapter(key)
		"open_home", "open_games", "open_movies":
			_open(action.trim_prefix("open_"))
		_:
			_request(action, {"workId": work, "key": key})


func _play() -> void:
	if screen == "event" and _can_play_event():
		_launch_event("play_event")
	elif not work.is_empty():
		_launch("launch_selection", work)


## Goes on where the viewer left off, or starts at the first event.
func _open_history() -> void:
	var history: String = library.history_of(work)
	var place: Dictionary = library.place_in(work)
	if not _last_read.has(history) and not place.is_empty():
		_last_read[history] = place["eventId"]
		if place["replaced"]:
			# The host says why this is another event than last time.
			_request("explain_place", {"workId": work, "key": place["eventId"]})
	_push("history", work, _last_read.get(history, library.first_event(work)))


## A story may name a game that this library does not have.
func _can_play_event() -> bool:
	return library.has_work(str(library.event(event).get("playWorkId", "")))


func _launch_event(action: String) -> void:
	var source: Dictionary = library.event(event)
	var target: String = source["playWorkId"]
	var edition: String = source.get("editionId", "")
	if edition.is_empty() or library.can_play(target, edition):
		_launch(action, target, edition)
	else:
		# Never start another edition silently. The viewer chooses.
		_request("open_sources", {"workId": target, "editionId": edition})


func _launch(action: String, target: String, edition: String = "") -> void:
	var details: Dictionary = {"workId": target, "returnTo": anchor()}
	if not edition.is_empty():
		details["editionId"] = edition
	_request(action, details)


func _select_chapter(chapter: String) -> void:
	event = library.first_event(work, chapter)
	for id: String in _nodes:
		if _nodes[id].get("bind") == "history.events":
			_focus_on(id)
			return


## Opens a primary destination. Back from it always returns to the entry screen.
func _open(destination: String) -> void:
	if not _has_screen(destination):
		_request("open_" + destination)
	elif destination == _theme["entry"]:
		_stack.clear()
		_show_screen(destination)
	elif _stack.is_empty():
		_push(destination)
	else:
		_stack.resize(1)
		_show_screen(destination)


func _push(route: String, next_work: String = work, next_event: String = event) -> void:
	if not _has_screen(route):
		_request("open_" + route, {"workId": next_work})
		return
	_stack.append({
		"screen": screen,
		"focus": focus,
		"work": work,
		"event": event,
		"in_filters": in_filters,
		"keys": _keys.duplicate(),
		"pages": _pages.duplicate(),
	})
	work = next_work
	event = next_event
	_show_screen(route)


func _back() -> void:
	if _stack.is_empty():
		_request("open_system")
		return
	var previous: Dictionary = _stack.pop_back()
	work = previous["work"]
	event = previous["event"]
	_keys = previous["keys"]
	_pages = previous["pages"]
	_load_screen(str(previous["screen"]))
	focus = previous["focus"]
	in_filters = previous["in_filters"]
	# The library can have changed since.
	_settle()


func _show_screen(id: String) -> void:
	_load_screen(id)
	for slot: String in _keys.keys():
		if slot.begins_with(id + "/"):
			_keys.erase(slot)
	for slot: String in _pages.keys():
		if slot.begins_with(id + "/"):
			_pages.erase(slot)
	in_filters = false
	_focus_on(_first_enabled(str(_screen(id)["initial"])))


func _load_screen(id: String) -> void:
	screen = id
	reader_pages.clear()
	_nodes.clear()
	for item: Dictionary in _screen(id)["nodes"]:
		_nodes[item["id"]] = item


## The initial control, or the nearest one that works. Tries controls below it first.
func _first_enabled(initial: String) -> String:
	var pending: Array[String] = [initial]
	var seen: Dictionary[String, bool] = {}
	while not pending.is_empty():
		var id: String = pending.pop_front()
		if seen.has(id):
			continue
		if not is_disabled(id):
			return id
		seen[id] = true
		for direction: String in ["down", "right", "up", "left"]:
			var next: String = _neighbor(id, direction)
			if not next.is_empty():
				pending.append(next)
	return initial


func _focus_on(id: String) -> void:
	focus = id
	in_filters = false
	var key: String = key_of(id)
	if not key.is_empty():
		_remember(key)


func _remember(key: String) -> void:
	_keys[_slot(focus)] = key
	var target: Dictionary = node(focus)
	if target.get("bind") == "history.events":
		event = key
		if is_timeline(target):
			# It is read right there.
			_last_read[library.history_of(work)] = key
	if target.get("updateSelection", false) and _is_work_list(target):
		work = key


## Nothing for a control that is no list.
func _list(id: String) -> MediaItems:
	if node(id).get("kind") in ["collection", "gallery", "navigation"]:
		return items_of(id)
	return MediaItems.new()


func _neighbor(id: String, direction: String) -> String:
	var nav: Dictionary = node(id).get("nav", {})
	return nav.get(direction, "")


func _has_filters(id: String) -> bool:
	return node(id).get("filterHeader", false)


func _slot(id: String) -> String:
	return "%s/%s" % [screen, id]


func _screen(id: String) -> Dictionary:
	for candidate: Dictionary in _theme["screens"]:
		if candidate["id"] == id:
			return candidate
	return {}


func _has_screen(id: String) -> bool:
	return not _screen(id).is_empty()


func _request(action: String, details: Dictionary = {}) -> void:
	var request: Dictionary = {"action": action}
	request.merge(details)
	_requests.append(request)


static func _is_work_list(target: Dictionary) -> bool:
	return str(target.get("bind", "")).begins_with("library.")
