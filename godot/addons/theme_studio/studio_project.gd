@tool
class_name StudioProject
extends RefCounted
## One open theme. Finished edits are saved at once, as soon as the document is valid.
##
## A blank page is not a valid theme yet, so its first edits wait here. `document` is what the
## designer sees, and `_saved` is the service's revision `head`.

signal updated
signal failed(message: String)
## Both sides changed the same property. Answer with `settle`.
signal conflicted(paths: Array[String])
signal _settled(keep_mine: bool)
signal _idle

var id: String
var head: int = 0
var document: Dictionary
## Problems in `document`, as `MediaThemeValidator` reports them.
var issues: Array[Dictionary] = []

var _client: StudioClient
var _saved: Dictionary = {}
var _newest: int = 0
## Earlier unsaved documents, for undo before the first save.
var _steps: Array[Dictionary] = []
var _syncing: bool = false
var _reverting: bool = false


func _init(client: StudioClient, project_id: String) -> void:
	_client = client
	id = project_id
	_client.changed.connect(_on_changed)


## Loads the head. Returns false if the project cannot be read.
func load_head() -> bool:
	var reply: Dictionary = await _client.run("studio_read", {"projectId": id})
	if not reply["ok"]:
		failed.emit(reply["message"])
		return false
	_take(reply)
	document = StudioKit.blank_theme(id) if _saved.is_empty() else _saved
	_check()
	return true


func close() -> void:
	_client.changed.disconnect(_on_changed)


func is_saved() -> bool:
	return document == _saved


func has_errors() -> bool:
	return issues.any(func(issue: Dictionary) -> bool: return issue["severity"] == "error")


## Replaces the document with an edited copy and saves it when it is valid.
func edit(next: Dictionary) -> void:
	if next == document:
		return
	_steps.append(document)
	document = next
	_check()
	_sync()


func undo() -> void:
	await _quiet()
	if not is_saved() and not _steps.is_empty():
		document = _steps.pop_back()
		_check()
		_sync()
		return
	await _revert("undo")


func redo() -> void:
	await _quiet()
	if is_saved() or _saved.is_empty() and _steps.is_empty():
		await _revert("redo")


func settle(keep_mine: bool) -> void:
	_settled.emit(keep_mine)


## Waits until nothing is being saved.
func _quiet() -> void:
	while _syncing or _reverting:
		await _idle


func _revert(direction: String) -> void:
	_reverting = true
	var reply: Dictionary = await _client.run("studio_revert", {
		"projectId": id,
		"baseRevision": head,
		"operationId": _operation(),
		"direction": direction,
	})
	_reverting = false
	if reply["ok"]:
		_newest = maxi(_newest, reply["revision"])
	elif reply["code"] == "REVISION_CONFLICT":
		_newest = maxi(_newest, reply["currentRevision"])
		failed.emit("Someone else just changed this theme. Look at it, then try again.")
	else:
		failed.emit(reply["message"])
	_idle.emit()
	await _sync()


func _on_changed(notice: Dictionary) -> void:
	if notice["projectId"] == id and notice["revision"] > _newest:
		_newest = notice["revision"]
		_sync()


## Pulls newer revisions and pushes local edits until both sides agree.
func _sync() -> void:
	if _syncing or _reverting:
		return
	_syncing = true
	while true:
		if _newest > head:
			if not await _pull():
				break
		elif not is_saved() and not has_errors():
			if not await _push():
				break
		else:
			break
	_syncing = false
	updated.emit()
	_idle.emit()


func _pull() -> bool:
	var reply: Dictionary = await _client.run("studio_read", {"projectId": id})
	if not reply["ok"]:
		failed.emit(reply["message"])
		return false
	var base: Dictionary = _saved
	_take(reply)
	if document == base or (base.is_empty() and _steps.is_empty()):
		document = StudioKit.blank_theme(id) if _saved.is_empty() else _saved
		_steps.clear()
	else:
		var merger: StudioMerge = StudioMerge.new()
		var merged: Dictionary = merger.merge(base, document, _saved)
		if not merger.conflicts.is_empty():
			conflicted.emit(merger.conflicts)
			var keep_mine: bool = await _settled
			merged = merger.merge(base, document, _saved, keep_mine)
		document = merged
	_check()
	return true


func _push() -> bool:
	var sent: Dictionary = document
	var reply: Dictionary = await _client.run("studio_apply", {
		"projectId": id,
		"baseRevision": head,
		"operationId": _operation(),
		"changes": StudioMerge.batch(_saved, sent),
	})
	if reply["ok"]:
		head = reply["revision"]
		_newest = maxi(_newest, head)
		_saved = sent
		if document == sent:
			_steps.clear()
		return true
	if reply["code"] == "REVISION_CONFLICT":
		_newest = maxi(_newest, reply["currentRevision"])
		return true
	failed.emit(reply["message"])
	return false


func _take(reply: Dictionary) -> void:
	head = reply["revision"]
	_newest = maxi(_newest, head)
	var content: Variant = reply["document"]
	_saved = content if content is Dictionary else {}


func _check() -> void:
	issues = MediaThemeValidator.validate(document)
	updated.emit()


static func _operation() -> String:
	return "studio-" + Crypto.new().generate_random_bytes(12).hex_encode()
