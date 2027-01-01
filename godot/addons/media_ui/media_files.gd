@tool
class_name MediaFiles
extends RefCounted
## Finds the themes, samples and programs that belong to this app.


## Whether this is a finished build, and not a source checkout.
static func is_packaged() -> bool:
	return OS.has_feature("template")


## The folder that holds `themes` and `fixtures`. In a finished build the programs are there too, except on
## macOS, where an app keeps them apart.
static func root() -> String:
	if is_packaged():
		var programs: String = OS.get_executable_path().get_base_dir()
		return programs.path_join("../Resources").simplify_path() if OS.get_name() == "macOS" else programs
	return ProjectSettings.globalize_path("res://").path_join("..").simplify_path()


## The path in a variable such as `STUDIO_CORE`, the program next to this one, or the newest one
## built in this checkout. Empty if there is none.
static func program(name_of: String) -> String:
	var chosen: String = OS.get_environment(name_of.to_upper().replace("-", "_"))
	if not chosen.is_empty():
		return chosen
	var file: String = name_of + (".exe" if OS.get_name() == "Windows" else "")
	var folders: Array[String] = [OS.get_executable_path().get_base_dir()]
	if not is_packaged():
		folders = [root().path_join("target/release"), root().path_join("target/debug")]
	# Linux systems that come as an image give every file the time 0.
	var newest: int = -1
	for folder: String in folders:
		var path: String = folder.path_join(file)
		if FileAccess.file_exists(path) and FileAccess.get_modified_time(path) > newest:
			newest = FileAccess.get_modified_time(path)
			chosen = path
	return chosen
