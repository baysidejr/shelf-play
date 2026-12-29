extends SceneTree
## NFR-8: measures the contrast of every text against the pixels that are really behind it, on every
## screen and sample library, and with colors that would make light text unreadable.
## Run with a renderer: godot --path godot --script res://tests/run_contrast.gd

const TIME_LIMIT: float = 240.0
const PAGE: Vector2i = Vector2i(1920, 1080)
## Every pixel would take minutes. Surfaces and pictures are much larger than this.
const STEP: int = 6
const THEMES: Array[String] = ["stadia", "column", "xbox-series-style", "switch-style",
	"big-picture-style"]
const LIGHT: Dictionary[String, String] = {
	"background": "#FFFFFF", "card": "#F5E6C8", "accent": "#FFEB3B"
}

var _failures: int = 0
var _worst: float = 21.0


## Pictures of one color. White is the worst that can be behind light text, and black behind dark text.
class PlainArt:
	extends MediaArtCache
	var color: Color
	## Box art instead of wide pictures.
	var are_covers: bool

	func _init(of: Color, covers: bool = false) -> void:
		super([], [])
		color = of
		are_covers = covers

	func _start(request: Dictionary) -> void:
		var extent: Vector2i = request["extent"]
		var image: Image = Image.create(extent.x, extent.y, false, Image.FORMAT_RGBA8)
		if are_covers:
			image = Image.create(300, 450, false, Image.FORMAT_RGBA8)
		image.fill(color)
		if request["source"] == AMBIENT:
			_soften(image, extent)
		elif are_covers:
			image = _fit(image, extent)
		_finish.bind(str(request["key"]), image).call_deferred()


## Notes where text goes instead of drawing it, so that only its background is on screen.
class TextFinder:
	extends MediaThemeStyle
	var found: Array[Dictionary] = []

	func text(canvas: CanvasItem, rect: Rect2, value: String, size: int, font: Font = regular,
		color: Color = ink, alignment: HorizontalAlignment = HORIZONTAL_ALIGNMENT_LEFT,
		centered: bool = false
	) -> float:
		var block: TextParagraph = paragraph(value, rect.size.x, size, font, alignment)
		block.max_lines_visible = maxi(1, floori(rect.size.y / font.get_height(size)))
		var height: float = block.get_size().y
		var offset: float = maxf(0.0, (rect.size.y - height) / 2.0) if centered else 0.0
		var width: float = minf(block.get_size().x, rect.size.x)
		var shift: float = 0.0
		if alignment == HORIZONTAL_ALIGNMENT_CENTER:
			shift = (rect.size.x - width) / 2.0
		_note(canvas, Rect2(rect.position + Vector2(shift, offset), Vector2(width, height)), value,
			color)
		return height

	func line(
		canvas: CanvasItem, block: TextParagraph, index: int, at: Vector2, color: Color = ink
	) -> void:
		_note(canvas, Rect2(at, block.get_line_size(index)), "line %d" % index, color)

	func _note(canvas: CanvasItem, rect: Rect2, value: String, color: Color) -> void:
		var view: MediaNodeView = canvas
		if value.is_empty() or view.navigator.is_disabled(str(view.data["id"])):
			return
		found.append({"text": value, "color": color, "node": view.data["id"],
			"rect": Rect2(view.position + rect.position, rect.size)})


func _initialize() -> void:
	# A script error stops the checks without ending the program.
	create_timer(TIME_LIMIT).timeout.connect(quit.bind(1))
	if DisplayServer.get_name() == "headless":
		printerr("There is no renderer")
		quit(1)
		return
	await process_frame
	for name_of: String in THEMES:
		var theme: Dictionary = _read("themes/%s.theme.json" % name_of)
		for file: String in DirAccess.get_files_at(_root().path_join("fixtures/projections")):
			await _check(name_of, theme, file.get_basename(), 1)
		await _check(name_of, theme, "mixed", 2)
		await _check(name_of + " with white pictures", theme, "mixed", 1, PlainArt.new(Color.WHITE))
		await _check(name_of + " with black pictures", theme, "mixed", 1, PlainArt.new(Color.BLACK))
		await _check(name_of + " with white covers", theme, "mixed", 1, PlainArt.new(Color.WHITE, true))
	var light: Dictionary = _read("themes/stadia.theme.json")
	for key: String in LIGHT:
		light["style"][key] = LIGHT[key]
	for screen: Dictionary in light["screens"]:
		for node: Dictionary in screen["nodes"]:
			if node["kind"] == "button":
				node["fill"] = "#FFFFFF"
	await _check("a light theme", light, "mixed", 1)
	var dark: Dictionary = _read("themes/xbox-series-style.theme.json")
	dark["style"]["textTone"] = "dark"
	await _check("dark text on dark colors", dark, "mixed", 1, PlainArt.new(Color.BLACK))
	await _check("dark text over white", dark, "mixed", 1, PlainArt.new(Color.WHITE))
	print("The lowest contrast is %.2f to 1" % _worst)
	if _failures == 0:
		print("All contrast checks passed")
	quit(1 if _failures > 0 else 0)


## `zoom` is 1 for a 1080p TV and 2 for a 4K one.
func _check(
	theme_name: String, theme: Dictionary, name_of: String, zoom: int, art: MediaArtCache = null
) -> void:
	var stage: SubViewport = SubViewport.new()
	stage.size = PAGE * zoom
	stage.size_2d_override = PAGE
	stage.size_2d_override_stretch = true
	stage.render_target_update_mode = SubViewport.UPDATE_ALWAYS
	root.add_child(stage)
	var view: MediaThemeView = MediaThemeView.new()
	stage.add_child(view)
	view.art = art
	view.open_sample(theme, name_of)
	var finder: TextFinder = TextFinder.new(
		theme, true, MediaThemeView.LARGE_TEXT if name_of == "large-text" else 1.0)
	finder.art = view.art
	view._style = finder
	for screen: Dictionary in theme["screens"]:
		var id: String = screen["id"]
		var where: String = "%s, %s, %s at %d" % [theme_name, name_of, id, PAGE.y * zoom]
		view.navigator = MediaNavigator.new(theme, view.navigator.library)
		view.navigator.start_on(id)
		view._build()
		view._update()
		# Controls ask for their pictures when they draw.
		await process_frame
		while view.art.is_busy():
			await process_frame
		finder.found.clear()
		for node: Node in view.get_children():
			var control: Control = node
			control.queue_redraw()
		await process_frame
		RenderingServer.force_draw()
		var behind: Image = stage.get_texture().get_image()
		_expect(not finder.found.is_empty(), "%s has text" % where)
		for item: Dictionary in finder.found:
			_measure(behind, item, zoom, where)
	stage.free()


func _measure(behind: Image, item: Dictionary, zoom: int, where: String) -> void:
	var found: Rect2 = item["rect"]
	var rect: Rect2i = Rect2i(Rect2(found.position * zoom, found.size * zoom)).intersection(
		Rect2i(Vector2i.ZERO, behind.get_size()))
	var lowest: float = 21.0
	for y: int in range(rect.position.y, rect.end.y, STEP * zoom):
		for x: int in range(rect.position.x, rect.end.x, STEP * zoom):
			lowest = minf(lowest, MediaThemeStyle.contrast(behind.get_pixel(x, y), item["color"]))
	_worst = minf(_worst, lowest)
	# The picture has 8 bits a color, so allow for rounding.
	_expect(lowest >= MediaThemeStyle.MIN_CONTRAST - 0.05, "%s: %s in %s has %.2f to 1" % [
		where, str(item["text"]).left(40), item["node"], lowest])


func _root() -> String:
	return ProjectSettings.globalize_path("res://").path_join("..")


func _read(path: String) -> Dictionary:
	return JSON.parse_string(FileAccess.get_file_as_string(_root().path_join(path)))


func _expect(condition: bool, message: String) -> void:
	if not condition:
		_failures += 1
		if _failures < 20:
			printerr("FAILED ", message)
