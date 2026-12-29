class_name TitlePage
extends SettingsPage
## The title that was selected when Settings opened.


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var work: String = _host.selected()
	if work.is_empty():
		return result
	var title: String = _host.library.view.title_of(work)
	result.append_array(FactsPage.new(_host).rows_for(work))
	result.append_array(await _host.timelines.rows_for_selected())
	result.append_array(await _host.tags.rows(work))
	result.append(SettingsRow.new("Hide %s" % title, hide.bind(work, true),
		"It leaves the shelves, and stays on this computer"))
	return result


func hide(work: String, hidden: bool) -> void:
	var title: String = _host.library.view.title_of(work)
	var reply: Dictionary = await _host.client.write("/works/%s/hidden" % work, {"hidden": hidden}, "",
		HTTPClient.METHOD_PUT)
	if reply["status"] != 204:
		_host.noticed.emit("That did not work. Try again.")
	elif hidden:
		_host.noticed.emit("%s is hidden. “Games and films” brings it back." % title)
