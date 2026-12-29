@tool
class_name StudioKit
extends RefCounted
## What Studio offers for each kind of control: a starting point, and the choices that suit it.
## The catalog decides what is allowed. This only keeps unhelpful choices out of the way.

const PAGE: Vector2 = Vector2(1920.0, 1080.0)
const SAFE_AREA: Rect2 = Rect2(80.0, 56.0, 1760.0, 968.0)
const DIRECTIONS: Array[String] = ["up", "down", "left", "right"]

const KINDS: Dictionary = {
	"navigation": {
		"title": "Navigation bar",
		"start": {
			"rect": [80, 56, 1760, 64],
			"items": [{"label": "Home", "destination": "home"}],
		},
		"fields": ["items", "preset"],
		"preset": ["icons"],
	},
	"image": {
		"title": "Image",
		"start": {"rect": [640, 360, 640, 360], "preset": "cover", "bind": "selection.backdrop"},
		"fields": ["bind", "assetId", "preset", "radius"],
		"preset": ["cover", "backdrop", "wallpaper", "surface"],
		"bind": ["selection.backdrop"],
	},
	"text": {
		"title": "Text",
		"start": {"rect": [640, 504, 640, 72], "label": "Text", "preset": "heading"},
		"fields": [
			"label", "bind", "preset", "fontSize", "align", "anchor", "fill", "opacity", "radius",
		],
		"preset": ["heading", "title-plate", "caption", "hints"],
		"bind": [
			"selection.title", "selection.summary", "selection.facts", "history.title", "event.title", "event.body",
			"clock.time", "controls.hints",
		],
	},
	"button": {
		"title": "Button",
		"start": {
			"rect": [800, 484, 320, 112],
			"label": "Button",
			"preset": "primary",
			"action": "launch_selection",
		},
		"fields": [
			"label", "action", "preset", "bind", "glyph", "accessibleName", "fontSize", "fill",
			"radius",
		],
		"preset": ["primary", "outline", "status", "glow-circle"],
		"bind": [
			"selection.next", "selection.story", "device.disc", "device.cartridge",
			"selection.title",
		],
	},
	"collection": {
		"title": "Collection",
		"start": {
			"rect": [80, 800, 1296, 224],
			"preset": "shelf",
			"bind": "library.recent",
			"action": "open_details",
			"columns": 3,
			"gap": 24,
		},
		"fields": [
			"bind", "action", "preset", "columns", "gap", "flow", "titles", "updateSelection",
			"filterHeader",
		],
		"preset": ["shelf", "poster", "text-list", "tiles", "capsules", "timeline"],
		"bind": [
			"library.recent", "library.played", "library.games", "library.movies",
			"history.highlights",
			"history.events", "history.chapters",
		],
	},
	"reader": {
		"title": "Reader",
		"start": {"rect": [80, 192, 1040, 640], "preset": "text-reader", "bind": "event.body"},
		"fields": ["bind", "preset", "fontSize"],
		"preset": ["text-reader"],
		"bind": ["event.body"],
	},
	"gallery": {
		"title": "Gallery",
		"start": {
			"rect": [1152, 192, 688, 640],
			"preset": "gallery",
			"bind": "event.artifacts",
			"action": "open_artifact",
		},
		"fields": ["bind", "action", "preset", "columns", "gap"],
		"preset": ["gallery"],
		"bind": ["event.artifacts"],
	},
}

const PICTURES: String = "*.png, *.jpg, *.jpeg, *.webp ; Pictures"

const PROBLEMS: Dictionary[String, String] = {
	"BAD_REFERENCE": "points to something that is not on this screen",
	"DUPLICATE_ID": "uses a name that is already taken",
	"FOCUS_UNREACHABLE": "cannot be reached with the remote",
	"INVALID_VALUE": "has a value that is not allowed",
	"MISSING_PROPERTY": "needs a value",
	"OUT_OF_BOUNDS": "goes past the edge of the page",
	"UNSUPPORTED_PROPERTY": "does not fit the other settings",
}


## A page with nothing on it. It becomes a valid theme once a control can take focus.
static func blank_theme(id: String) -> Dictionary:
	return {
		"schemaVersion": 1,
		"id": id,
		"title": id.capitalize(),
		"canvas": [1920, 1080],
		"style": {
			"background": "#121212",
			"card": "#2A2A2A",
			"accent": "#3D6FD9",
			"focus": "#FFFFFF",
			"focusWidth": 4,
			"corner": 8,
		},
		"motion": {
			"liftPx": 4, "focusMs": 160, "fadeMs": 160, "curve": "ease-out", "reduced": "instant"
		},
		"entry": "home",
		"screens": [blank_screen("home")],
	}


static func blank_screen(id: String) -> Dictionary:
	return {"id": id, "initial": "", "nodes": []}


static func new_node(kind: String, id: String) -> Dictionary:
	var node: Dictionary = {"id": id, "kind": kind}
	var start: Dictionary = KINDS[kind]["start"]
	node.merge(start.duplicate(true))
	return node


static func can_focus(node: Dictionary) -> bool:
	return MediaThemeCatalog.DATA["components"][node["kind"]]["focusable"]


## `base`, or `base-2` and so on when it is taken.
static func free_id(base: String, taken: Array[String]) -> String:
	var id: String = base
	var number: int = 2
	while taken.has(id):
		id = "%s-%d" % [base, number]
		number += 1
	return id


static func is_id(text: String) -> bool:
	return RegEx.create_from_string("\\A[a-z][a-z0-9-]{0,63}\\z").search(text) != null


## A valid ID made from any text, such as a file name.
static func to_id(text: String, fallback: String) -> String:
	var plain: String = RegEx.create_from_string("[^a-z0-9]+").sub(text.to_lower(), "-", true)
	plain = RegEx.create_from_string("^[^a-z]+").sub(plain, "").left(64).trim_suffix("-")
	return fallback if plain.is_empty() else plain


static func words(name: String) -> String:
	return name.replace(".", " ").replace("-", " ").capitalize()


## New rectangles that line every control up with `anchor`. `edge` is left, center, right, top,
## middle or bottom.
static func aligned(rects: Dictionary[String, Array], anchor: String, edge: String) -> Dictionary[String, Array]:
	var axis: int = 0 if edge in ["left", "center", "right"] else 1
	var share: float = {
		"left": 0.0, "top": 0.0, "center": 0.5, "middle": 0.5, "right": 1.0, "bottom": 1.0
	}[edge]
	var fixed: Array = rects[anchor]
	var line: float = fixed[axis] + fixed[axis + 2] * share
	var result: Dictionary[String, Array] = rects.duplicate(true)
	for rect: Array in result.values():
		var limit: int = int(PAGE[axis]) - int(rect[axis + 2])
		rect[axis] = clampi(roundi(line - rect[axis + 2] * share), 0, limit)
	return result


## New rectangles with equal gaps along an axis. The outermost controls stay where they are.
static func spread(rects: Dictionary[String, Array], axis: int) -> Dictionary[String, Array]:
	var result: Dictionary[String, Array] = rects.duplicate(true)
	var ordered: Array = result.values()
	ordered.sort_custom(func(a: Array, b: Array) -> bool: return a[axis] < b[axis])
	var last: Array = ordered[-1]
	var room: float = float(last[axis] - ordered[0][axis])
	for rect: Array in ordered.slice(0, -1):
		room -= rect[axis + 2]
	var gap: float = room / (ordered.size() - 1)
	var next: float = ordered[0][axis]
	for rect: Array in ordered.slice(0, -1):
		rect[axis] = clampi(roundi(next), 0, int(PAGE[axis]) - int(rect[axis + 2]))
		next += rect[axis + 2] + gap
	return result


## A problem in words, with the screen and control it is about.
static func explain(issue: Dictionary, document: Dictionary) -> Dictionary:
	var parts: PackedStringArray = str(issue["path"]).split("/", false)
	var screen: Dictionary = {}
	var node: Dictionary = {}
	if parts.size() > 1 and parts[0] == "screens":
		screen = document["screens"][int(parts[1])]
		if parts.size() > 3 and parts[2] == "nodes":
			node = screen["nodes"][int(parts[3])]
	var result: Dictionary = {"screen": screen.get("id", ""), "node": node.get("id", "")}
	if not screen.is_empty() and screen["nodes"].is_empty():
		result["text"] = "%s is empty. Add a control." % screen["id"]
	elif not screen.is_empty() and node.is_empty() and parts[parts.size() - 1] == "initial":
		result["text"] = "%s needs a control that can take focus." % screen["id"]
	else:
		var subject: String = result["node"] if not node.is_empty() else str(result["screen"])
		var last: String = parts[parts.size() - 1] if not parts.is_empty() else ""
		if not last.is_empty() and not last.is_valid_int():
			subject = "%s: %s" % [subject, words(last)]
		var code: String = issue["code"]
		result["text"] = "%s %s." % [subject, PROBLEMS.get(code, code)]
	return result
