class_name PreviewWorker
extends RefCounted
## Draws one frame of a theme, or steps through it with remote keys, then exits. It uses made-up
## data and only records what a theme asks for. `studio-core` starts it, through `worker.gd` in a
## source checkout and with `--preview` in a finished build.
## The job holds a tool's arguments, a `document` and a `history` or null. Otherwise it holds a
## `document` and the `fixtures` to try it on.
## Only a picture needs a renderer.

const PAGE: Vector2 = Vector2(1920.0, 1080.0)
const QUIET_FRAMES: int = 3

var _tree: SceneTree


func _init(tree: SceneTree) -> void:
	_tree = tree


## Takes the paths of the job, of the result and, for a picture, of the picture.
func run(arguments: PackedStringArray) -> void:
	var job: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(arguments[0]))
	var picture: String = arguments[2] if arguments.size() > 2 else ""
	if not picture.is_empty() and DisplayServer.get_name() == "headless":
		printerr("There is no renderer")
		_tree.quit(1)
		return
	# Nothing moves unless `advance` says so.
	Engine.time_scale = 0.0
	await _tree.process_frame
	var view: MediaThemeView = MediaThemeView.new()
	var result: Dictionary
	if job.has("fixtures"):
		_tree.root.add_child(view)
		result = {"failed": _failures(view, job)}
	elif picture.is_empty():
		_tree.root.add_child(view)
		_open(view, job)
		result = {"trace": _trace(view, job["inputs"])}
	else:
		var stage: SubViewport = _stage(job)
		stage.add_child(view)
		_open(view, job)
		# Controls ask for their pictures when they draw. The clock starts once all have arrived.
		# One that arrives can make a control draw again and ask for the next.
		var quiet: int = 0
		while quiet < QUIET_FRAMES:
			await _tree.process_frame
			quiet = 0 if view.art.is_busy() else quiet + 1
		view.advance(float(job["timeMs"]) / 1000.0)
		await _tree.process_frame
		RenderingServer.force_draw()
		if stage.get_texture().get_image().save_png(picture) != OK:
			_tree.quit(1)
			return
		result = {
			"focus": "%s/%s" % [view.navigator.screen, view.navigator.focus],
			"bounds": _bounds(view),
		}
	var file: FileAccess = FileAccess.open(arguments[1], FileAccess.WRITE)
	file.store_string(JSON.stringify(result))
	file.close()
	_tree.quit()


## A picture of any size shows the whole page, with bars where the shape differs.
func _stage(job: Dictionary) -> SubViewport:
	var stage: SubViewport = SubViewport.new()
	stage.size = Vector2i(int(job["width"]), int(job["height"]))
	var zoom: float = minf(stage.size.x / PAGE.x, stage.size.y / PAGE.y)
	var logical: Vector2 = Vector2(stage.size) / zoom
	stage.size_2d_override = Vector2i(logical.round())
	stage.size_2d_override_stretch = true
	stage.render_target_update_mode = SubViewport.UPDATE_ALWAYS
	RenderingServer.set_default_clear_color(Color.BLACK)
	_tree.root.add_child(stage)
	stage.canvas_transform = Transform2D(0.0, ((logical - PAGE) / 2.0).round())
	return stage


func _open(view: MediaThemeView, job: Dictionary) -> void:
	view.art = MediaThemeView.sample_art(str(job["assets"]))
	var history: Variant = job["history"]
	view.open_sample(job["document"], str(job["fixture"]), history if history is Dictionary else {})
	view.start_on(str(job["screenId"]))


## The screens where nothing takes focus on some sample library.
func _failures(view: MediaThemeView, job: Dictionary) -> Array[Dictionary]:
	var failed: Array[Dictionary] = []
	var screens: Array = job["document"]["screens"]
	view.art = MediaThemeView.sample_art(str(job["assets"]))
	for fixture: String in job["fixtures"]:
		for index: int in screens.size():
			var id: String = screens[index]["id"]
			view.open_sample(job["document"], fixture)
			view.start_on(id)
			if view.navigator.screen != id or view.navigator.is_disabled(view.navigator.focus):
				failed.append({"fixture": fixture, "path": "/screens/%d" % index})
	return failed


func _trace(view: MediaThemeView, inputs: Array) -> Array[Dictionary]:
	var intents: Array[String] = []
	view.requested.connect(func(request: Dictionary) -> void:
		intents.append(("%s %s" % [request["action"], request.get("workId", "")]).strip_edges()))
	var trace: Array[Dictionary] = []
	for input: String in inputs:
		intents.clear()
		view.press(input)
		var selected: String = view.navigator.focused_key()
		trace.append({
			"screenId": view.navigator.screen,
			"nodeId": view.navigator.focus,
			"selected": null if selected.is_empty() else selected,
			"intents": intents.duplicate(),
		})
	return trace


func _bounds(view: MediaThemeView) -> Array[Dictionary]:
	var bounds: Array[Dictionary] = []
	for node: MediaNodeView in view.get_children():
		var rect: Rect2i = Rect2i(node.get_rect())
		bounds.append({
			"id": node.data["id"],
			"rect": [rect.position.x, rect.position.y, rect.size.x, rect.size.y],
		})
	return bounds
