@tool
class_name StoryForm
extends StudioFields
## Edits a history, one of its chapters or one of its events.

signal id_entered(id: String)
signal date_entered(date: String)
## Adds a picture from a file. `row` is the place in the event's artifacts.
signal picture_wanted(row: int)

## Games that a history can be about: ID to title.
var games: Dictionary[String, String] = {}
## The editions of each game: ID to label.
var editions: Dictionary[String, Dictionary] = {}


func show_history(document: Dictionary) -> void:
	if _keep(["history"], document):
		return
	_add_heading("History")
	_add_named("workId", "Game", _named_choice(["workId"], games))
	_add_line("title", "What viewers see when they open the history")
	_add_paragraph("introduction", 5)
	_show_values()


func show_chapter(chapter: Dictionary) -> void:
	if _keep(["chapter", chapter["id"]], chapter):
		return
	_add_heading("Chapter")
	_add_line("title", "")
	_add_id()
	_show_values()


func show_event(event: Dictionary) -> void:
	var sources: Array = event["sources"]
	var artifacts: Array = event["artifacts"]
	var layout: Array = ["event", event["id"], assets, event.get("playWorkId")]
	layout.append(sources.map(func(item: Dictionary) -> Array: return item.keys()))
	layout.append(artifacts.map(func(item: Dictionary) -> Array: return [item["id"], item["kind"]]))
	if _keep(layout, event):
		return
	_add_heading("Event")
	_add_line("title", "")
	_add_named("date", "Date", _line(["date"], date_entered.emit),
		"1994, 1994-07 or 1994-07-16. Leave it empty if nobody knows.")
	_add_line("displayDate", "How the TV writes the date")
	_add_named("approximate", "Approximate", _check(["approximate"]))
	_add_named("category", "Category", _choice(["category"], StoryKit.CATEGORIES, false))
	_add_named("featured", "Highlight", _check(["featured"]),
		"Prefer this event in the short version on the game's page")
	_add_paragraph("summary", 3)
	_add_paragraph("body", 9)
	_add_play_target(str(event.get("playWorkId", "")))
	_add_heading("Sources")
	for index: int in sources.size():
		_add_source(index, sources[index].has("url"))
	add_child(StudioUi.row([
		_adder("sources/add-link", "Add a link", "sources", {"label": "", "url": "https://"}),
		_adder("sources/add-file", "Add a file", "sources",
			{"label": "", "assetId": _first_asset()}),
	]))
	_add_heading("Pictures and pages")
	for index: int in artifacts.size():
		_add_artifact(index, str(artifacts[index]["kind"]))
	var taken: Array[String] = StudioMerge.ids(artifacts)
	add_child(_adder("artifacts/add", "Add a picture or page", "artifacts",
		StoryKit.blank_artifact(StudioKit.free_id("picture", taken), _first_asset())))
	_add_id()
	_show_values()


func _add_play_target(work: String) -> void:
	_add_heading("Play from this event")
	_add_named("playWorkId", "Game", _named_choice(["playWorkId"], games, true))
	if work.is_empty():
		return
	var known: Dictionary[String, String] = {}
	known.assign(editions.get(work, {}))
	_add_named("editionId", "Edition", _named_choice(["editionId"], known, true),
		"None plays whichever copy is installed")


func _add_source(index: int, is_link: bool) -> void:
	_add_item_line("sources", index, "label", "Source %d" % (index + 1))
	if is_link:
		_add_item_line("sources", index, "url", "Address")
	else:
		_add_item("sources", index, "assetId", "File",
			_choice(["sources", index, "assetId"], assets, false, false))
	add_child(_remover("sources", index))


func _add_artifact(index: int, kind: String) -> void:
	# Only pictures can be added so far, so recordings appear only if the history already has them.
	var kinds: Array[String] = ["image", "page"]
	if kind in kinds:
		_add_item("artifacts", index, "kind", "Kind",
			_choice(["artifacts", index, "kind"], kinds, false))
	_add_item("artifacts", index, "assetId", "File",
		_choice(["artifacts", index, "assetId"], assets, false, false))
	add_child(StudioUi.button("Add a file…", "Copies a PNG, JPEG or WebP file into this workspace",
		func() -> void: picture_wanted.emit(index)))
	_add_item_line("artifacts", index, "caption", "Caption")
	if kind in kinds:
		_add_item_line("artifacts", index, "alt", "Description", "For someone who cannot see it")
	else:
		_add_item_line("artifacts", index, "transcript", "Transcript")
	_add_item_line("artifacts", index, "credit", "Credit")
	_add_item_line("artifacts", index, "rights", "Rights", "Why you may show it")
	add_child(_remover("artifacts", index))


func _add_id() -> void:
	_add_named("id", "Name", _line(["id"], id_entered.emit),
		"Each viewer's place depends on it, so keep it once the history is published.")


func _add_named(key: String, text: String, control: Control, hint: String = "") -> void:
	_editors[key] = control
	_add_row(text, control, hint)


func _add_line(key: String, hint: String) -> void:
	_add_named(key, StudioKit.words(key), _line([key], func(text: String) -> void:
		_send([key], text)), hint)


func _add_paragraph(key: String, lines: int) -> void:
	add_child(StudioUi.title(StudioKit.words(key)))
	_editors[key] = _paragraph([key], lines)
	add_child(_editors[key])


func _add_item(list: String, index: int, key: String, text: String, control: Control,
	hint: String = ""
) -> void:
	_add_named("%s/%d/%s" % [list, index, key], text, control, hint)


func _add_item_line(list: String, index: int, key: String, text: String, hint: String = "") -> void:
	var path: Array = [list, index, key]
	_add_item(list, index, key, text, _line(path, func(value: String) -> void:
		_send(path, value)), hint)


func _adder(name_of: String, text: String, list: String, item: Dictionary) -> Button:
	var button: Button = StudioUi.button(text, "", func() -> void:
		var next: Array = _source[list].duplicate(true)
		next.append(item)
		changed.emit([list], next))
	_editors[name_of] = button
	return button


func _remover(list: String, index: int) -> Button:
	return StudioUi.button("Remove", "", func() -> void:
		var next: Array = _source[list].duplicate(true)
		next.remove_at(index)
		changed.emit([list], next))


func _first_asset() -> String:
	return "" if assets.is_empty() else assets[0]


## A choice that shows a title for each ID. An ID that is not known here stays, and says so.
func _named_choice(
	path: Array, names: Dictionary[String, String], optional: bool = false
) -> OptionButton:
	var button: OptionButton = _choice(path, names.keys(), optional, false)
	_refreshers.append(func() -> void:
		for index: int in button.item_count:
			var id: Variant = button.get_item_metadata(index)
			if id == "":
				button.set_item_text(index, "Choose…")
			elif id != null:
				button.set_item_text(index, names.get(id, "%s (not in this library)" % id)))
	return button
