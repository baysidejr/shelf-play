class_name CoreClient
extends Node
## Talks to `media-core`, and starts it when it is not running. "Local runtime boundary" in the
## design document describes the connection.

## Something changed. `topics` says what, and is empty when everything has to be read again.
signal changed(topics: Array[String])

const API_VERSION: int = 1
const START_SECONDS: float = 20.0
## A service that was cut off leaves its address behind. On Windows nothing says that nobody is there.
const JOIN_SECONDS: float = 2.0
const RETRY_SECONDS: float = 0.1
const REPLY_SECONDS: float = 30.0
const UNREACHABLE: int = 0
## Reading a longer reply would hold up a frame.
const LONG_REPLY: int = 32 * 1024

var data: String

## Where the game that is being played was started from, or empty.
var return_to: Dictionary = {}

var _base: String = ""
var _token: String = ""
var _epoch: String = ""
var _seq: String = "0"


## Returns an empty string once connected, or what went wrong.
func open(directory: String) -> String:
	data = directory
	var deadline: int = Time.get_ticks_msec() + int(START_SECONDS * 1000.0)
	var started: bool = false
	while is_inside_tree() and Time.get_ticks_msec() < deadline:
		var joined: Dictionary = await _join()
		if joined["status"] == 200:
			_listen(_token)
			return ""
		if joined["status"] == 409:
			return joined["body"]["message"]
		if not started:
			# A second one exits by itself, so it does no harm if one is just starting.
			var program: String = MediaFiles.program("media-core")
			if program.is_empty():
				return "Build the library service first: cargo build --release -p media-core"
			if OS.create_process(program, ["--data", data]) < 0:
				return "The library service could not start: %s" % program
			started = true
		await get_tree().create_timer(RETRY_SECONDS).timeout
	return "The library service did not start in time."


## Tells the service that this session ended on purpose.
func close() -> void:
	if not _token.is_empty():
		var headers: PackedStringArray = _headers()
		_token = ""
		await _send(HTTPClient.METHOD_DELETE, "/session", headers)


## Returns the `status` of the reply, or `UNREACHABLE`, and its `body`.
func read(path: String) -> Dictionary:
	return await _ask(HTTPClient.METHOD_GET, path)


func write(
	path: String, body: Dictionary, key: String = "", method: HTTPClient.Method = HTTPClient.METHOD_POST
) -> Dictionary:
	return await _ask(method, path, JSON.stringify(body), key)


## Runs something beside the frames, and waits for it.
func beside(work: Callable) -> void:
	var task: int = WorkerThreadPool.add_task(work)
	while not WorkerThreadPool.is_task_completed(task):
		await get_tree().process_frame
	WorkerThreadPool.wait_for_task_completion(task)


## The bytes and type of a picture. Empty if there is none.
func picture(id: String) -> Array:
	var answer: Array = await _raw(HTTPClient.METHOD_GET, "/assets/" + id, _headers())
	if answer.is_empty() or answer[1] != 200:
		return []
	for header: String in answer[2]:
		if header.to_lower().begins_with("content-type: image/"):
			return [answer[3], header.to_lower().trim_prefix("content-type: image/")]
	return []


## Asks once more after a lost connection. That is safe, because every write can be repeated.
func _ask(
	method: HTTPClient.Method, path: String, body: String = "", key: String = ""
) -> Dictionary:
	var extra: PackedStringArray = [] if key.is_empty() else ["Idempotency-Key: " + key]
	var reply: Dictionary = await _send(method, path, _headers() + extra, body)
	if not reply["status"] in [UNREACHABLE, 401] or not (await open(data)).is_empty():
		return reply
	changed.emit([] as Array[String])
	return await _send(method, path, _headers() + extra, body)


func _join() -> Dictionary:
	var nothing: Dictionary = {"status": UNREACHABLE, "body": null}
	var file: String = data.path_join("core.endpoint.json")
	if not FileAccess.file_exists(file):
		return nothing
	var endpoint: Variant = JSON.parse_string(FileAccess.get_file_as_string(file))
	if endpoint is not Dictionary:
		return nothing
	_base = "http://%s/v1" % endpoint["address"]
	var hello: String = JSON.stringify({"secret": endpoint["secret"], "version": API_VERSION})
	var headers: PackedStringArray = ["Content-Type: application/json"]
	var reply: Dictionary = await _send(HTTPClient.METHOD_POST, "/session", headers, hello, JOIN_SECONDS)
	if reply["status"] != 200:
		return reply
	_token = reply["body"]["token"]
	return await _start_reading()


func _start_reading() -> Dictionary:
	var start: Dictionary = await _send(HTTPClient.METHOD_GET, "/bootstrap", _headers())
	if start["status"] == 200:
		_epoch = start["body"]["epoch"]
		_seq = start["body"]["seq"]
		var body: Dictionary = start["body"]
		return_to = body.get("returnTo", {})
	return start


## Runs until this session ends.
func _listen(token: String) -> void:
	while is_inside_tree() and _token == token:
		var path: String = "/events?epoch=%s&after=%s" % [_epoch, _seq]
		var reply: Dictionary = await _send(HTTPClient.METHOD_GET, path, _headers())
		if _token != token or not is_inside_tree():
			return
		if reply["status"] != 200:
			await get_tree().create_timer(1.0).timeout
			if _token == token and (await open(data)).is_empty():
				changed.emit([] as Array[String])
				return
			continue
		if reply["body"]["kind"] == "resync_required":
			await _start_reading()
			changed.emit([] as Array[String])
			continue
		_seq = reply["body"]["seq"]
		var topics: Array[String] = []
		for event: Dictionary in reply["body"]["events"]:
			if not topics.has(event["topic"]):
				topics.append(event["topic"])
		if not topics.is_empty():
			changed.emit(topics)


func _headers() -> PackedStringArray:
	return ["Content-Type: application/json", "Authorization: Bearer " + _token]


func _send(
	method: HTTPClient.Method, path: String, headers: PackedStringArray, body: String = "",
	seconds: float = REPLY_SECONDS
) -> Dictionary:
	var answer: Array = await _raw(method, path, headers, body, seconds)
	if answer.is_empty():
		return {"status": UNREACHABLE, "body": null}
	var bytes: PackedByteArray = answer[3]
	var reply: Dictionary = {"status": answer[1], "body": null}
	if bytes.size() > LONG_REPLY:
		await beside(_parse.bind(bytes, reply))
	elif not bytes.is_empty():
		_parse(bytes, reply)
	return reply


static func _parse(bytes: PackedByteArray, reply: Dictionary) -> void:
	reply["body"] = JSON.parse_string(bytes.get_string_from_utf8())


func _raw(
	method: HTTPClient.Method, path: String, headers: PackedStringArray, body: String = "",
	seconds: float = REPLY_SECONDS
) -> Array:
	var request: HTTPRequest = HTTPRequest.new()
	request.timeout = seconds
	# Otherwise it takes one step in each frame, and a page of the library takes many. The app cannot
	# close before a thread is done, so the one that waits for news has none.
	request.use_threads = not path.begins_with("/events")
	add_child(request)
	if request.request(_base + path, headers, method, body) != OK:
		request.queue_free()
		return []
	var answer: Array = await request.request_completed
	request.queue_free()
	return answer if answer[0] == HTTPRequest.RESULT_SUCCESS else []
