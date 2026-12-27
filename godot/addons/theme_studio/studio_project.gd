@tool
class_name StudioProject
extends RefCounted
## One open theme or history. Finished edits are saved at once, as soon as the document is valid.
##
## A blank page is not a valid theme yet, so its first edits wait here. They are also kept in a
## draft file, so nothing is lost when Studio closes. `document` is what the designer sees, and
## `_saved` is the service's revision `head`.

signal updated
signal failed(message: String)
## Both sides changed the same property. Answer with `settle`.
signal conflicted(paths: Array[String])
signal _settled(keep_mine: bool)
signal _idle

var id: String
## `theme` or `history`.
var kind: String
var head: int = 0
var document: Dictionary
## Problems in `document`, as `MediaThemeValidator` or, for a history, the service reports them.
var issues: Array[Dictionary] = []
## What the TV gets for the last version of a history that had no errors.
var view: Dictionary = {}

var _client: StudioClient
var _saved: Dictionary = {}
var _newest: int = 0
## Earlier unsaved documents, for undo before the first save.
var _steps: Array[Dictionary] = []
## The service has yet to check this version of a history.
var _unchecked: bool = false
var _syncing: bool = false
var _reverting: bool = false


func _init(client: StudioClient, project_id: String, project_kind: String) -> void:
	_client = client
	id = project_id
	kind = project_kind
	_client.changed.connect(_on_changed)


## Loads the head. Returns false if the project cannot be read.
func load_head() -> bool:
	var reply: Dictionary = await _client.run("studio_read", {"projectId": id})
	if not reply["ok"]:
		failed.emit(reply["message"])
		return false
	_take(reply)
	document = _blank() if _saved.is_empty() else _saved
	if not await _resume():
		_check()
	_sync()
	return true


func close() -> void:
	_client.changed.disconnect(_on_changed)


## Goes back to the draft from last time. If someone has saved since, the two are combined.
func _resume() -> bool:
	if not FileAccess.file_exists(_draft_file()):
		return false
	var draft: Variant = JSON.parse_string(FileAccess.get_file_as_string(_draft_file()))
	if draft is not Dictionary:
		return false
	var kept: Dictionary = StudioClient.whole_numbers(draft)
	if kept["revision"] != head:
		var arguments: Dictionary = {"projectId": id, "revision": kept["revision"]}
		var reply: Dictionary = await _client.run("studio_read", arguments)
		if not reply["ok"]:
			return false
		var newest: int = _newest
		_take(reply)
		_newest = newest
	_steps.append(_blank() if _saved.is_empty() else _saved)
	document = kept["document"]
	_check()
	return true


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


## Packs the saved revision into one file. Returns a `message`, and the file's `path` or nothing.
func export_package() -> Dictionary:
	var revision: int = head
	var reply: Dictionary = await _client.run("studio_export", {
		"projectId": id, "revision": revision, "operationId": _operation()
	})
	if not reply["ok"]:
		var found: Array = reply["issues"]
		var message: String = reply["message"] if found.is_empty() else str(found[0]["message"])
		return {"path": "", "message": message}
	var extension: String = "mctheme" if kind == "theme" else "mchistory"
	var file: String = "%s-%d.%s" % [reply["packageId"], revision, extension]
	return {
		"path": _client.packages_directory().path_join(file),
		"message": "Exported %s. Nothing is installed yet." % file,
	}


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
		failed.emit("Someone else just changed this. Look at it, then try again.")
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
		elif _unchecked:
			if not await _check_history():
				break
		elif not is_saved() and not has_errors():
			if not await _push():
				break
		else:
			break
	_syncing = false
	_keep_draft()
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
		document = _blank() if _saved.is_empty() else _saved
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
	if kind == "theme":
		issues = MediaThemeValidator.validate(document)
	else:
		_unchecked = true
	_keep_draft()
	updated.emit()


func _check_history() -> bool:
	var sent: Dictionary = document
	var reply: Dictionary = await _client.check_history(JSON.stringify(sent))
	if not reply["ok"]:
		failed.emit(reply["message"])
		return false
	if document == sent:
		_unchecked = false
		issues.assign(reply["issues"])
		if reply["history"] is Dictionary:
			view = reply["history"]
		updated.emit()
	return true


func _blank() -> Dictionary:
	return StudioKit.blank_theme(id) if kind == "theme" else StoryKit.blank_history(id)


## Writes unsaved edits to a file, or removes it once they are saved.
func _keep_draft() -> void:
	if is_saved() or _steps.is_empty():
		if FileAccess.file_exists(_draft_file()):
			DirAccess.remove_absolute(_draft_file())
		return
	DirAccess.make_dir_recursive_absolute(_client.drafts_directory())
	var file: FileAccess = FileAccess.open(_draft_file(), FileAccess.WRITE)
	if file != null:
		file.store_string(JSON.stringify({"revision": head, "document": document}))


func _draft_file() -> String:
	return _client.drafts_directory().path_join(id + ".json")


static func _operation() -> String:
	return "studio-" + Crypto.new().generate_random_bytes(12).hex_encode()
