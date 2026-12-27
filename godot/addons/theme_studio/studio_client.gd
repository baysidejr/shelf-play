@tool
class_name StudioClient
extends Node
## Talks to the authoring service, and starts it when it is not running.
## "The private authoring connection" in the design document describes the protocol.

## A commit by any client, this one included.
signal changed(notice: Dictionary)
signal connection_lost

const START_SECONDS: float = 10.0
const RETRY_SECONDS: float = 0.1
const REPLY_SECONDS: float = 30.0
const UNREACHABLE: Dictionary = {
	"ok": false,
	"code": "SERVICE_UNREACHABLE",
	"message": "The authoring service did not answer.",
	"retryable": true,
	"issues": [],
}

var _base: String = ""
var _token: String = ""
var _latest: int = 0
var _workspace: String = ""


## Returns an empty string once connected, or what went wrong.
func open(workspace: String) -> String:
	_workspace = workspace
	DirAccess.make_dir_recursive_absolute(workspace)
	var deadline: int = Time.get_ticks_msec() + int(START_SECONDS * 1000.0)
	var started: bool = false
	while Time.get_ticks_msec() < deadline:
		if await _join():
			_listen(_token)
			return ""
		if not started:
			var program: String = find_program("studio-core")
			if program.is_empty():
				return "Build the authoring service first: cargo build --release -p studio-core"
			if OS.create_process(program, ["--workspace", workspace]) < 0:
				return "The authoring service could not start: %s" % program
			started = true
		await get_tree().create_timer(RETRY_SECONDS).timeout
	return "The authoring service did not start in time."


## The commands that let an AI client on this computer edit the same workspace, by client name.
## Empty when the program they start is not built.
func ai_commands() -> Dictionary[String, String]:
	var program: String = find_program("theme-mcp")
	if program.is_empty():
		return {}
	var server: String = 'theme-studio -- "%s" --workspace "%s"' % [program, _workspace]
	return {
		"Claude Code": "claude mcp add --scope user " + server,
		"Codex": "codex mcp add " + server,
	}


func close() -> void:
	if _token.is_empty():
		return
	var headers: PackedStringArray = _headers()
	_token = ""
	await _send(HTTPClient.METHOD_DELETE, "/session", headers)


## Runs a tool and returns its result. Check `ok` first.
func run(tool_name: String, arguments: Dictionary) -> Dictionary:
	var path: String = "/tools/" + tool_name
	var body: String = JSON.stringify(arguments)
	var reply: Dictionary = await _send(HTTPClient.METHOD_POST, path, _headers(), body)
	if reply["ok"] or not reply["code"] in ["SERVICE_UNREACHABLE", "NO_SESSION"]:
		return reply
	# The service may have stopped. An exact retry is safe, because it carries its operation ID.
	if not (await open(_workspace)).is_empty():
		return reply
	return await _send(HTTPClient.METHOD_POST, path, _headers(), body)


func projects() -> Array[Dictionary]:
	var reply: Dictionary = await _send(HTTPClient.METHOD_GET, "/projects", _headers())
	var found: Array[Dictionary] = []
	found.assign(reply.get("projects", []))
	return found


## The IDs of the pictures that a theme may name.
func assets() -> Array[String]:
	var reply: Dictionary = await _send(HTTPClient.METHOD_GET, "/assets", _headers())
	var found: Array[String] = []
	for asset: Dictionary in reply.get("assets", []):
		found.append(asset["assetId"])
	return found


## Copies a picture into the workspace, which approves it. Returns its ID, or nothing if that failed.
func add_picture(path: String, taken: Array[String]) -> String:
	DirAccess.make_dir_recursive_absolute(assets_directory())
	var id: String = StudioKit.free_id(
		StudioKit.to_id(path.get_file().get_basename(), "picture").left(60), taken
	)
	var file: String = "%s.%s" % [id, path.get_extension().to_lower()]
	var copied: Error = DirAccess.copy_absolute(path, assets_directory().path_join(file))
	return id if copied == OK else ""


## Checks a history without saving it. Returns its `document`, its `issues`, and as `history` what
## the TV gets once nothing is wrong.
func check_history(text: String) -> Dictionary:
	var body: String = JSON.stringify({"text": text})
	var reply: Dictionary = await _send(
		HTTPClient.METHOD_POST, "/histories/check", _headers(), body
	)
	if reply["ok"] or not (await open(_workspace)).is_empty():
		return reply
	return await _send(HTTPClient.METHOD_POST, "/histories/check", _headers(), body)


## Where edits wait until they can be saved.
func drafts_directory() -> String:
	return _workspace.path_join("drafts")


## Where the designer's own pictures go.
func assets_directory() -> String:
	return _workspace.path_join("assets")


## Where finished packages go.
func packages_directory() -> String:
	return _workspace.path_join("packages")


## The newest build of a program in this checkout, or the path in a variable such as `STUDIO_CORE`.
static func find_program(program: String) -> String:
	var chosen: String = OS.get_environment(program.to_upper().replace("-", "_"))
	if not chosen.is_empty():
		return chosen
	var root: String = ProjectSettings.globalize_path("res://").path_join("../target").simplify_path()
	var file: String = program + (".exe" if OS.get_name() == "Windows" else "")
	var newest: int = 0
	for profile: String in ["release", "debug"]:
		var path: String = root.path_join(profile).path_join(file)
		if FileAccess.file_exists(path) and FileAccess.get_modified_time(path) > newest:
			newest = FileAccess.get_modified_time(path)
			chosen = path
	return chosen


func _join() -> bool:
	var file: String = _workspace.path_join("studio.endpoint.json")
	if not FileAccess.file_exists(file):
		return false
	var endpoint: Variant = JSON.parse_string(FileAccess.get_file_as_string(file))
	if endpoint is not Dictionary:
		return false
	_base = "http://%s/v1" % endpoint["address"]
	var hello: Dictionary = {
		"secret": endpoint["secret"],
		"caller": {"name": "studio", "grants": ["read", "edit", "export"]},
	}
	var headers: PackedStringArray = ["Content-Type: application/json"]
	var reply: Dictionary = await _send(
		HTTPClient.METHOD_POST, "/session", headers, JSON.stringify(hello)
	)
	if not reply["ok"]:
		return false
	_token = reply["token"]
	_latest = reply["latest"]
	return true


## Runs until this session ends.
func _listen(token: String) -> void:
	while is_inside_tree() and _token == token:
		var path: String = "/changes?after=%d" % _latest
		var reply: Dictionary = await _send(HTTPClient.METHOD_GET, path, _headers())
		if _token != token:
			return
		if not reply["ok"]:
			connection_lost.emit()
			return
		for notice: Dictionary in reply["changes"]:
			_latest = notice["sequence"]
			changed.emit(notice)


func _headers() -> PackedStringArray:
	return ["Content-Type: application/json", "Authorization: Bearer " + _token]


func _send(
	method: HTTPClient.Method, path: String, headers: PackedStringArray, body: String = ""
) -> Dictionary:
	var request: HTTPRequest = HTTPRequest.new()
	request.timeout = REPLY_SECONDS
	add_child(request)
	if request.request(_base + path, headers, method, body) != OK:
		request.queue_free()
		return UNREACHABLE
	var answer: Array = await request.request_completed
	request.queue_free()
	var bytes: PackedByteArray = answer[3]
	if answer[0] != HTTPRequest.RESULT_SUCCESS:
		return UNREACHABLE
	var reply: Variant = JSON.parse_string(bytes.get_string_from_utf8())
	if reply is not Dictionary or not reply.has("ok"):
		return UNREACHABLE
	return whole_numbers(reply)


## Godot reads every JSON number as a float. Documents only hold whole numbers.
static func whole_numbers(value: Variant) -> Variant:
	if value is float:
		var number: float = value
		return int(number) if number == floorf(number) else number
	if value is Array:
		var items: Array = value
		return items.map(whole_numbers)
	if value is Dictionary:
		var map: Dictionary = value
		var result: Dictionary = {}
		for key: Variant in map:
			result[key] = whole_numbers(map[key])
		return result
	return value
