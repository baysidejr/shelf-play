class_name DraftPage
extends SettingsPage
## A timeline that Claude wrote, for the owner to read before it counts.

var _timeline: Dictionary
var _draft: Dictionary
var _events: Array[Dictionary] = []


func _init(host: LiveHost, timeline: Dictionary, draft: Dictionary) -> void:
	super(host)
	_timeline = timeline
	_draft = draft
	for chapter: Dictionary in draft["view"]["chapters"]:
		for event: Dictionary in chapter["events"]:
			_events.append(event)


func rows() -> Array[SettingsRow]:
	var about: String = "It joins %s, for every theme" % _timeline["title"]
	var left_out: int = _draft["leftOut"]
	if left_out > 0:
		about += ". Left out for want of a source: %d" % left_out
	var result: Array[SettingsRow] = [
		SettingsRow.new("Keep this timeline", _keep, about),
		SettingsRow.new("Throw it away", _throw_away),
	]
	for index: int in _events.size():
		var event: Dictionary = _events[index]
		result.append(SettingsRow.new(str(event["title"]), _read_from.bind(index),
			str(event["summary"]), str(event["displayDate"])))
	return result


func _keep() -> void:
	if await _host.timelines.keep(_timeline, _draft["replaces"]):
		_host.noticed.emit("%s has its timeline now." % _timeline["title"])
		_host.settings.close_guest()


func _throw_away() -> void:
	if await _host.timelines.throw_away(_timeline):
		_host.settings.close_guest()


func _read_from(index: int) -> void:
	while index < _events.size():
		var event: Dictionary = _events[index]
		var sources: Array[String] = []
		for source: Dictionary in event["sources"]:
			sources.append("%s (%s)" % [source["label"], str(source["url"]).get_slice("/", 2)])
		var text: String = "%s\n\n%s\n\nSources: %s" % [
			event["displayDate"], event["body"], ", ".join(sources)]
		var is_last: bool = index == _events.size() - 1
		var rows_below: Array[String] = ["Close"]
		if not is_last:
			rows_below.push_front("Next event")
		if await _host.ask(str(event["title"]), text, rows_below) != 0 or is_last:
			return
		index += 1
