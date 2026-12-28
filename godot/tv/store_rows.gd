class_name StoreRows
extends RefCounted
## What Settings offers for the stores: their country, and forgetting a sign-in.

var _host: LiveHost


func _init(host: LiveHost) -> void:
	_host = host


func rows() -> Dictionary[String, Callable]:
	var result: Dictionary[String, Callable] = {"Store: buy games on GOG and Steam": _host.open_store}
	var reply: Dictionary = await _host.client.read("/store/settings")
	if reply["status"] != 200:
		return result
	var settings: Dictionary = reply["body"]
	result["Country for store prices"] = _choose_country.bind(settings)
	for store: String in settings["kept"]:
		result["Sign out of %s in the Store" % StorePart.NAMES[store]] = _forget.bind(store)
	return result


func _choose_country(settings: Dictionary) -> void:
	var names: Array[String] = []
	var chosen: int = 0
	for country: Dictionary in settings["countries"]:
		if country["code"] == settings["country"]:
			chosen = names.size()
		names.append(country["name"])
	var choice: int = await _host.ask("Which country do you buy in?",
		"Prices and money depend on it. A store you are signed in to uses the country of your account.",
		names, func(sheet: Sheet) -> void: sheet.chosen = chosen)
	if choice < 0:
		return
	var reply: Dictionary = await _host.client.write("/choices",
		{"storeCountry": settings["countries"][choice]["code"]}, "", HTTPClient.METHOD_PUT)
	if reply["status"] == 204:
		_host.noticed.emit("The Store shows prices for %s." % names[choice])
	else:
		_host.say_why(reply)


func _forget(store: String) -> void:
	var reply: Dictionary = await _host.client.write(
		"/store/kept/" + store, {}, "", HTTPClient.METHOD_DELETE)
	if reply["status"] == 204:
		_host.noticed.emit("%s asks you to sign in next time." % StorePart.NAMES[store])
	else:
		_host.say_why(reply)
