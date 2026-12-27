extends SceneTree
## The designer's half of AC-13: opens a project that an AI client built, checks that it is the
## Stadia example, and changes one thing in the inspector. `crates/theme-mcp/tests/preview.rs`
## starts it. Run: godot --headless --path godot --script res://tests/designer_edit.gd -- <workspace> <project>

const TIME_LIMIT: float = 30.0


func _initialize() -> void:
	# A script error stops the edit without ending the program.
	create_timer(TIME_LIMIT).timeout.connect(quit.bind(1))
	var arguments: PackedStringArray = OS.get_cmdline_user_args()
	var studio: Studio = Studio.new()
	root.add_child(studio)
	await process_frame
	await studio.start(arguments[0])
	await studio.open_project(arguments[1])
	if studio.project.document.is_empty() or studio.project.has_errors():
		printerr("The project did not open: ", studio.project.issues)
		quit(1)
		return
	studio.show_screen("home")
	studio.select("title")
	var size: SpinBox = studio.inspector.editor("rect/2")
	size.value = 1000
	await studio.project._quiet()
	var saved: bool = studio.project.is_saved()
	await studio.client.close()
	quit(0 if saved else 1)
