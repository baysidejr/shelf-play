class_name StoreRows
extends SettingsPage
## What Settings offers for the stores: their country, and forgetting a sign-in.

func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = [
		SettingsRow.new("Open the Store", _open, "Buy games on GOG and Steam")]
	var settings: Dictionary = await _read("/store/settings")
	if settings.is_empty():
		return result
	var country: String = "This computer's"
	for one: Dictionary in settings["countries"]:
		if one["code"] == settings["country"]:
			country = one["name"]
	result.append(SettingsRow.new("Country for store prices", _choose_country.bind(settings),
		"Prices and money depend on it", country))
	# Somebody with an account signs out under Games and films.
	var accounts: Dictionary = await _read("/accounts?busy=true")
	var signed_in: Array = (accounts.get("accounts", []) as Array).filter(
		func(account: Dictionary) -> bool: return account["signedIn"])
	for store: String in settings["kept"]:
		if signed_in.any(func(account: Dictionary) -> bool: return account["store"] == store):
			continue
		result.append(SettingsRow.new("Sign out of %s in the Store" % StorePart.NAMES[store],
			_forget.bind(store), "Also empties its cart on this TV"))
	return result


func _open() -> void:
	_host.settings.closed.emit()
	_host.open_store()


func _choose_country(settings: Dictionary) -> void:
	var names: Array[String] = []
	var chosen: int = 0
	for country: Dictionary in settings["countries"]:
		if country["code"] == settings["country"]:
			chosen = names.size()
		names.append(country["name"])
	var choice: int = await _pick("Which country do you buy in?",
		"Prices and money depend on it. A store you are signed in to uses the country of your account.",
		names, chosen)
	if choice < 0:
		return
	await _choose({"storeCountry": settings["countries"][choice]["code"]},
		"The Store shows prices for %s." % names[choice])


func _forget(store: String) -> void:
	var reply: Dictionary = await _host.client.write(
		"/store/kept/" + store, {}, "", HTTPClient.METHOD_DELETE)
	if reply["status"] == 204:
		_host.noticed.emit("%s asks you to sign in next time." % StorePart.NAMES[store])
	else:
		_host.say_why(reply)
