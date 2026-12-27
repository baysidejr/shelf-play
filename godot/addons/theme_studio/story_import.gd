@tool
class_name StoryImport
extends ConfirmationDialog
## Takes a history as a file or as pasted JSON, and says what to fix before it can come in.

signal accepted(document: Dictionary)

const CHECK_SECONDS: float = 0.3
## The service takes 1 MiB, and quoting the text makes it longer.
const MAX_BYTES: int = 700 * 1024

var text: CodeEdit = CodeEdit.new()
var problems: ItemList = ItemList.new()

var _client: StudioClient
var _timer: Timer = Timer.new()
var _document: Dictionary = {}


func _init(client: StudioClient) -> void:
	_client = client
	title = "Import a history"
	ok_button_text = "Import"
	dialog_hide_on_ok = false
	var rows: VBoxContainer = VBoxContainer.new()
	rows.add_child(StudioUi.button("Choose a file…", "A history as JSON", func() -> void:
		StudioUi.ask_for_file(self, "*.json ; Histories", open_file)))
	text.placeholder_text = "Or paste the JSON here"
	text.gutters_draw_line_numbers = true
	text.size_flags_vertical = Control.SIZE_EXPAND_FILL
	text.text_changed.connect(_on_text_changed)
	rows.add_child(text)
	problems.custom_minimum_size.y = 140.0
	rows.add_child(problems)
	add_child(rows)
	_timer.one_shot = true
	_timer.timeout.connect(check)
	add_child(_timer)
	get_ok_button().disabled = true
	confirmed.connect(func() -> void:
		accepted.emit(_document)
		queue_free())
	canceled.connect(queue_free)


func open_file(path: String) -> void:
	var bytes: PackedByteArray = FileAccess.get_file_as_bytes(path)
	if bytes.size() > MAX_BYTES:
		_show(["This file is larger than 700 KB."])
		return
	var content: String = bytes.get_string_from_utf8()
	if content.to_utf8_buffer() != bytes:
		_show(["This file is not UTF-8 text. Save it as UTF-8 and choose it again."])
		return
	text.text = content
	await check()


## Checks the text as it is now.
func check() -> void:
	var sent: String = text.text
	if sent.strip_edges().is_empty():
		_show([])
		return
	var reply: Dictionary = await _client.check_history(sent)
	if text.text != sent:
		return
	if not reply["ok"]:
		_show([str(reply["message"])])
		return
	var lines: Array[String] = []
	for issue: Dictionary in reply["issues"]:
		var place: String = issue["path"]
		var start: String = place + "  " if not place.is_empty() else ""
		lines.append("%s%s %s" % [start, issue["message"], issue["repair"]])
	_show(lines)
	if lines.is_empty():
		_document = reply["document"]
		get_ok_button().disabled = false
		var view: Dictionary = reply["history"]
		problems.add_item("%s: %d events, ready to import." % [view["title"], view["eventCount"]])


func _on_text_changed() -> void:
	get_ok_button().disabled = true
	_timer.start(CHECK_SECONDS)


func _show(lines: Array[String]) -> void:
	get_ok_button().disabled = true
	problems.clear()
	for line: String in lines:
		var index: int = problems.add_item(line)
		problems.set_item_tooltip(index, line)
