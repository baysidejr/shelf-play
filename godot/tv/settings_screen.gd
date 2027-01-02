class_name SettingsScreen
extends Control
## Everything that the owner can choose, page by page. It looks like the theme on the TV.

signal closed
signal _typed(text: String)

const EDGE: float = 80.0
const TOP: float = 164.0
const TABS: float = 380.0
const LIST: float = 540.0
const BOTTOM: float = 48.0

## The same as last time, until the app closes.
static var _last_page: int = 0

var host: LiveHost
var tabs: SettingsTabs
var list: SettingsList
var keys: SecretKeys
var is_busy: bool = false

var _style: MediaThemeStyle
var _pages: Dictionary[String, SettingsPage] = {}
## Counts what was asked for, so that a late answer about another page is left out.
var _asked: int = 0
var _key_title: String = ""
## Something to read that stands in for the page until Back.
var _guest: SettingsPage
var _guest_title: String = ""


func _init(live: LiveHost, style: MediaThemeStyle, first: String = "") -> void:
	host = live
	_style = style
	size = Vector2(1920.0, 1080.0)
	clip_contents = true
	_pages = {
		"Look": LookPage.new(live),
		"Games and films": FoldersPage.new(live),
		"Game information": FactsPage.new(live),
		"This title": TitlePage.new(live),
		"Timelines": live.timelines,
		"Film player": FilmsPage.new(live),
		"Online services": ServicesPage.new(live),
		"Store": StoreRows.new(live),
		"This computer": ComputerPage.new(live),
		"About": AboutPage.new(live),
	}
	var height: float = size.y - TOP - BOTTOM
	var art: MediaArtCache = style.art
	tabs = SettingsTabs.new(style, art, Rect2(EDGE, TOP, TABS, height))
	tabs.names.assign(_pages.keys())
	tabs.place = maxi(0, tabs.names.find(first) if not first.is_empty() else _last_page)
	tabs.moved.connect(_turn)
	list = SettingsList.new(style, art, Rect2(LIST, TOP, size.x - LIST - EDGE, height))
	list.chosen.connect(_use)
	keys = SecretKeys.new(style, art, Rect2(EDGE, TOP + 72.0, size.x - 2.0 * EDGE, 700.0))
	keys.entered.connect(func(text: String) -> void: _typed.emit(text))
	keys.hide()
	for part: StorePart in [tabs, list, keys]:
		add_child(part)


func _ready() -> void:
	tabs.grab_focus()
	await load_page(true)


## Shows the same page in the colors of another theme.
func restyle(style: MediaThemeStyle) -> void:
	_style = style
	for part: StorePart in [tabs, list, keys]:
		part.style = style
		part.queue_redraw()
	queue_redraw()


func _draw() -> void:
	_style.page(self, Rect2(Vector2.ZERO, size))
	var title: String = _guest_title if _guest != null else "Settings"
	if keys.visible:
		title = _key_title
	_style.text(self, Rect2(EDGE, 56.0, size.x - 2.0 * EDGE, 72.0), title,
		roundi(48 * _style.text_scale), _style.bold)


## Remote keys go here while no sheet is open.
func press(input: String) -> void:
	if input.is_empty() or is_busy and not keys.visible:
		return
	if keys.visible:
		if input == "back":
			_typed.emit("")
		else:
			keys.press(input)
	elif input == "home" or input == "menu" or (input == "back" and tabs.has_focus()):
		closed.emit()
	elif list.has_focus():
		if input in ["back", "left"] and _guest != null:
			close_guest()
			await load_page(true)
		elif input in ["back", "left"]:
			tabs.grab_focus()
		else:
			list.press(input)
	elif input in ["right", "ok"]:
		if not list.rows.is_empty():
			list.grab_focus()
	else:
		tabs.press(input)


func _input(event: InputEvent) -> void:
	if host.sheet != null or host.editor != null:
		return
	if event is InputEventMouseButton:
		var click: InputEventMouseButton = event
		if click.pressed and click.button_index == MOUSE_BUTTON_RIGHT:
			press("back")
		return
	if event is InputEventMouse:
		return
	if event is InputEventKey and keys.visible and keys.type(event as InputEventKey):
		get_viewport().set_input_as_handled()
		return
	var input: String = MediaRemoteInput.read(event)
	if not input.is_empty():
		get_viewport().set_input_as_handled()
		press(input)


## Takes the focus back after a sheet.
func take_focus() -> void:
	if keys.visible:
		keys.grab_focus()
	elif is_busy or list.has_focus():
		list.grab_focus()
	else:
		tabs.grab_focus()


## Lets somebody type the key of a service. Empty after Back.
func ask_for_key(title: String) -> String:
	_key_title = title
	keys.start_again()
	_show_keys(true)
	var text: String = await _typed
	_show_keys(false)
	return text


func _show_keys(shown: bool) -> void:
	keys.visible = shown
	tabs.visible = not shown
	list.visible = not shown
	if shown:
		keys.grab_focus()
	else:
		list.grab_focus()
	queue_redraw()


func page() -> String:
	return tabs.names[tabs.place]


## Reads what the page shows now.
func load_page(from_top: bool = false) -> void:
	_asked += 1
	var asked: int = _asked
	var shown: SettingsPage = _guest if _guest != null else _pages[page()]
	var rows: Array[SettingsRow] = await shown.rows()
	if asked == _asked and is_inside_tree():
		list.message = "There is nothing to choose here now."
		list.fill(rows, from_top)


## Shows something in the place of the page, with a title of its own.
func show_guest(guest: SettingsPage, title: String) -> void:
	_guest = guest
	_guest_title = title
	list.place = 0
	queue_redraw()


## Reads it again while somebody looks at it.
func news_for_guest(guest: SettingsPage) -> void:
	if _guest == guest and not is_busy and host.sheet == null:
		await load_page()


func close_guest() -> void:
	_guest = null
	list.place = 0
	queue_redraw()


## Reads a page again while somebody looks at it.
func news_for(name_of: String) -> void:
	if page() == name_of and _guest == null and not is_busy and host.sheet == null:
		await load_page()


func _turn() -> void:
	_last_page = tabs.place
	await load_page(true)


func _use(row: SettingsRow) -> void:
	if is_busy:
		return
	is_busy = true
	await row.act.call()
	is_busy = false
	if is_inside_tree():
		await load_page()
		if host.sheet == null:
			list.grab_focus()
