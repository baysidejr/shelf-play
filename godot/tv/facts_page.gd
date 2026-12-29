class_name FactsPage
extends SettingsPage
## Who says what a game is: its year, maker, genres, ratings and description.

const SCRAPERS: Array[String] = ["off", "igdb", "thegamesdb"]
const NAMES: Array[String] = ["Nobody else", "IGDB", "TheGamesDB"]


func rows() -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	var now: Dictionary = await _read("/choices")
	if now.is_empty():
		return result
	var stores: bool = now["storeFacts"]
	result.append(SettingsRow.switch("Ask GOG and Steam about your games", stores,
		_ask_stores.bind(not stores), "Year, maker, genres, ratings and a description, without a key"))
	var scraper: String = now["scraper"]
	result.append(SettingsRow.new("Then ask", _choose_scraper.bind(scraper),
		"Fills the gaps, and knows games from other places", NAMES[SCRAPERS.find(scraper)]))
	if scraper != "off":
		result.append_array(await ServicesPage.new(_host).rows([scraper]))
	return result


## For "This title".
func rows_for(work: String) -> Array[SettingsRow]:
	var result: Array[SettingsRow] = []
	if _host.library.view.is_game(work):
		result.append(SettingsRow.new("About %s" % _host.library.view.title_of(work), _tell.bind(work),
			"Everything that is known about it"))
	return result


func _ask_stores(wanted: bool) -> void:
	await _choose({"storeFacts": wanted}, "GOG and Steam are asked about your games now."
		if wanted else "GOG and Steam are not asked any more. What they said stays.")


func _choose_scraper(now: String) -> void:
	var text: String = "IGDB belongs to Twitch, and has ratings from critics. TheGamesDB is made by volunteers. "
	text += "Both want a key of your own, and get only the titles and store numbers of your games."
	var choice: int = await _pick("Who else should be asked?", text, NAMES, SCRAPERS.find(now))
	if choice < 0 or not await _choose({"scraper": SCRAPERS[choice]}):
		return
	if choice == 0:
		_host.noticed.emit("Nobody else is asked about your games.")
		return
	var reply: Dictionary = await _host.client.read("/keys")
	if reply["status"] != 200:
		_host.say_why(reply)
		return
	for key: Dictionary in reply["body"]:
		if key["name"] == SCRAPERS[choice] and key["state"] == "missing":
			await ServicesPage.new(_host).set_up(SCRAPERS[choice])
			return
	_host.noticed.emit("%s is asked about your games now." % NAMES[choice])


func _tell(work: String) -> void:
	var view: MediaLibraryView = _host.library.view
	var known: Dictionary = view.about(work)
	var text: String = "Nobody has said anything about it yet." if known.is_empty() else full_text(known)
	if await _host.ask(view.title_of(work), text, ["Close", "Ask again"]) != 1:
		return
	var reply: Dictionary = await _host.client.write("/works/%s/facts" % work, {})
	if reply["status"] == 204:
		_host.noticed.emit("Asking again. This can take a minute.")
	else:
		_host.say_why(reply)


static func full_text(known: Dictionary) -> String:
	var lines: Array[String] = []
	if known.has("year"):
		lines.append("First released: %d" % known["year"])
	for part: Array in [["Made by", "developers"], ["Published by", "publishers"], ["Genres", "genres"],
		["Ways to play", "modes"]]:
		var names: Array = known.get(part[1], [])
		if not names.is_empty():
			lines.append("%s: %s" % [part[0], ", ".join(names)])
	if known.has("age"):
		lines.append("Age: %s" % known["age"])
	for rating: Dictionary in known.get("ratings", []):
		lines.append("Rating: %d%% %s, from %d ratings" % [rating["percent"],
			MediaLibraryView.RATED_BY[rating["origin"]], rating["count"]])
	var origins: Array[String] = []
	for origin: String in known.get("origins", []):
		origins.append({"gog": "GOG", "steam": "Steam", "igdb": "IGDB.com", "thegamesdb": "TheGamesDB.net"}[origin])
	lines.append("From: %s" % ", ".join(origins))
	var text: String = "\n".join(lines)
	return "%s\n\n%s" % [known["description"], text] if known.has("description") else text
