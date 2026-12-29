@tool
class_name MediaArtCache
extends RefCounted
## Loads pictures by name, off the main thread, at the size they are drawn.
##
## A view asks for the picture it shows now, each time it draws. A late picture is therefore never
## drawn in the wrong place: it only lands in the cache.

## A picture is ready, or turned out to be unreadable.
signal arrived

## Pictures from the theme's package, and from the library.
const THEME: String = "theme"
const LIBRARY: String = "library"
## The colors of a library picture without its shapes, dark enough for light text.
const AMBIENT: String = "ambient"
const AMBIENT_SPOTS: Vector2i = Vector2i(8, 5)
## The name under which a whole picture keeps its own soft colors, which fill the rest of its box.
const SOFT: String = "soft"
const SOFT_SIZE: Vector2i = Vector2i(96, 64)
## If two files share an ID, the first of these counts, here and in `studio-core`.
const EXTENSIONS: Array[String] = ["jpeg", "jpg", "png", "webp"]
## Pictures at least this wide say how light they are where text can stand on them.
const WALLPAPER: int = 1200
## Scenes are at least this wide for their height, and covers are not.
const WIDE: float = 1.2
const LIGHTS: Dictionary[String, Rect2] = {
	"left": Rect2(0.0, 0.0, 0.55, 1.0),
	"top": Rect2(0.0, 0.0, 1.0, 0.22),
	"bottom": Rect2(0.0, 0.55, 1.0, 0.45),
}
const MAX_BYTES: int = 64 * 1024 * 1024
const MAX_PIXELS: int = 16 * 1024 * 1024
## Older requests are for screens that the viewer has already left.
const MAX_WAITING: int = 24

## Where each source looks, first match first.
var _directories: Dictionary[String, Array]
## Least recently used first. Unreadable pictures are kept as `null`, so they load only once.
var _ready: Dictionary[String, Texture2D] = {}
var _bytes: int = 0
## Newest last.
var _waiting: Array[Dictionary] = []
var _loading: String = ""
## The running load, or -1.
var _task: int = -1


func _init(theme: Array[String], library: Array[String]) -> void:
	_directories = {THEME: theme, LIBRARY: library, AMBIENT: library}


## The picture for a box of the size `extent`, or `null` while it is loading and when there is none. If it
## `is_whole`, it keeps its own shape, for `MediaThemeStyle.cover`. Otherwise it is cropped to the box, but
## a cover in a wide box always stays whole, because a crop would only leave a strip of it.
func picture(source: String, id: String, extent: Vector2i, is_whole: bool = false) -> Texture2D:
	if id.is_empty() or extent.x < 1 or extent.y < 1:
		return null
	var key: String = "%s/%s/%dx%d" % [source, id, extent.x, extent.y]
	if is_whole:
		key += "/whole"
	if _ready.has(key):
		var found: Texture2D = _ready[key]
		_ready.erase(key)
		_ready[key] = found
		return found
	if key != _loading:
		var waiting: int = _waiting.find_custom(
			func(request: Dictionary) -> bool: return request["key"] == key)
		if waiting >= 0:
			_waiting.remove_at(waiting)
		elif _waiting.size() >= MAX_WAITING:
			_waiting.pop_front()
		_waiting.append({"key": key, "source": source, "id": id, "extent": extent,
			"is_whole": is_whole})
		_next()
	return null


func is_busy() -> bool:
	return not _loading.is_empty()


## Loads one picture on a worker thread. A test can replace this to finish in another order.
func _start(request: Dictionary) -> void:
	# The theme can close during a load, so the task never touches the cache itself.
	var cache: WeakRef = weakref(self)
	var directories: Array = _directories[request["source"]]
	_task = WorkerThreadPool.add_task(func() -> void:
		var is_ambient: bool = request["source"] == AMBIENT
		var image: Image = _load(
			directories, str(request["id"]), AMBIENT_SPOTS * 8 if is_ambient else request["extent"],
			request["is_whole"])
		if is_ambient and image != null:
			_soften(image, request["extent"])
		elif image != null and image.get_width() >= WALLPAPER:
			_note_lights(image)
		_deliver.bind(cache, str(request["key"]), image).call_deferred())


static func _deliver(cache: WeakRef, key: String, image: Image) -> void:
	var target: MediaArtCache = cache.get_ref()
	if target != null:
		target._wait()
		target._finish(key, image)


## Godot needs this once for each task, and must not shut down during one.
func _wait() -> void:
	if _task >= 0:
		WorkerThreadPool.wait_for_task_completion(_task)
		_task = -1


func _notification(what: int) -> void:
	# Methods can't be called on an object that is going away.
	if what == NOTIFICATION_PREDELETE and _task >= 0:
		WorkerThreadPool.wait_for_task_completion(_task)


func _finish(key: String, image: Image) -> void:
	var texture: Texture2D = null
	if image != null:
		texture = ImageTexture.create_from_image(image)
		for region: String in LIGHTS:
			if image.has_meta(region):
				texture.set_meta(region, image.get_meta(region))
		if image.has_meta(SOFT):
			texture.set_meta(SOFT, ImageTexture.create_from_image(image.get_meta(SOFT)))
		_bytes += image.get_data_size()
	_ready[key] = texture
	while _bytes > MAX_BYTES and _ready.size() > 1:
		var oldest: String = _ready.keys()[0]
		if _ready[oldest] != null:
			var size: Vector2i = _ready[oldest].get_size()
			_bytes -= size.x * size.y * 4
		_ready.erase(oldest)
	_loading = ""
	_next()
	arrived.emit()


func _next() -> void:
	if not _loading.is_empty() or _waiting.is_empty():
		return
	# The newest request is the one on screen.
	var request: Dictionary = _waiting.pop_back()
	_loading = request["key"]
	_start(request)


static func _load(directories: Array, id: String, extent: Vector2i, is_whole: bool) -> Image:
	for directory: String in directories:
		var path: String = _find(directory, id)
		if not path.is_empty():
			return _read(path, extent, is_whole)
	return null


static func _find(directory: String, id: String) -> String:
	for extension: String in EXTENSIONS:
		var path: String = directory.path_join("%s.%s" % [id, extension])
		if FileAccess.file_exists(path):
			return path
	return ""


static func _read(path: String, extent: Vector2i, is_whole: bool) -> Image:
	var image: Image = Image.new()
	if image.load(path) != OK or image.is_empty():
		return null
	if image.get_width() * image.get_height() > MAX_PIXELS:
		return null
	var is_cover: bool = image.get_size().aspect() < WIDE and extent.aspect() >= WIDE
	return _fit(image, extent) if is_whole or is_cover else _cover(image, extent)


## The brightest spot of each region, from 0 to 1.
static func _note_lights(image: Image) -> void:
	var small: Image = image.duplicate()
	small.resize(64, 36, Image.INTERPOLATE_BILINEAR)
	for region: String in LIGHTS:
		var where: Rect2 = LIGHTS[region]
		var most: float = 0.0
		for y: int in range(int(where.position.y * 36.0), int(where.end.y * 36.0)):
			for x: int in range(int(where.position.x * 64.0), int(where.end.x * 64.0)):
				var color: Color = small.get_pixel(x, y)
				most = maxf(most, maxf(color.r, maxf(color.g, color.b)))
		image.set_meta(region, most)


## Leaves a few spots of color that run into each other.
static func _soften(image: Image, extent: Vector2i) -> void:
	image.resize(AMBIENT_SPOTS.x, AMBIENT_SPOTS.y, Image.INTERPOLATE_LANCZOS)
	for y: int in AMBIENT_SPOTS.y:
		for x: int in AMBIENT_SPOTS.x:
			var color: Color = Color(image.get_pixel(x, y), 1.0)
			# A little darker than text needs, because the curves between spots overshoot.
			image.set_pixel(x, y,
				MediaThemeStyle.readable(color, MediaThemeStyle.MUTED_TEXT).darkened(0.12))
	image.resize(extent.x, extent.y, Image.INTERPOLATE_CUBIC)


## Crops to the shape of `extent` and shrinks to it. Never enlarges. It keeps the middle, or the upper part
## of a tall picture, because that is where a poster has its faces.
static func _cover(image: Image, extent: Vector2i) -> Image:
	var size: Vector2 = image.get_size()
	var zoom: float = maxf(extent.x / size.x, extent.y / size.y)
	var crop: Vector2i = Vector2i((Vector2(extent) / zoom).round()).clamp(
		Vector2i.ONE, image.get_size()
	)
	var rest: Vector2 = image.get_size() - crop
	var share: Vector2 = Vector2(0.5, 0.2 if size.y > size.x else 0.5)
	var result: Image = image.get_region(Rect2i(Vector2i(rest * share), crop))
	result.convert(Image.FORMAT_RGBA8)
	if zoom < 1.0:
		result.resize(extent.x, extent.y, Image.INTERPOLATE_LANCZOS)
	return result


## Shrinks to fit into `extent` with nothing cut off. Never enlarges.
static func _fit(image: Image, extent: Vector2i) -> Image:
	var size: Vector2 = image.get_size()
	var zoom: float = minf(extent.x / size.x, extent.y / size.y)
	image.convert(Image.FORMAT_RGBA8)
	var soft: Image = image.duplicate()
	_soften(soft, SOFT_SIZE)
	if zoom < 1.0:
		var small: Vector2i = Vector2i((size * zoom).round()).max(Vector2i.ONE)
		image.resize(small.x, small.y, Image.INTERPOLATE_LANCZOS)
	image.set_meta(SOFT, soft)
	return image
