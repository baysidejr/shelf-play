class_name SettingsTabs
extends StorePart
## The pages of Settings. Moving along them shows each one.

signal moved

const ROW: float = 76.0
const GAP: float = 8.0
const PADDING: float = 24.0
const MARK: float = 6.0

var names: Array[String] = []
var place: int = 0


func _init(look: MediaThemeStyle, pictures: MediaArtCache, rect: Rect2) -> void:
	super(look, pictures, rect)
	mouse_filter = Control.MOUSE_FILTER_STOP


func _gui_input(event: InputEvent) -> void:
	var at: int = clicked(event, ROW + GAP, names.size())
	if at >= 0:
		accept_event()
		grab_focus()
		go_to(at)


func press(input: String) -> bool:
	if not input in ["up", "down"]:
		return false
	go_to(clampi(place + (1 if input == "down" else -1), 0, names.size() - 1))
	return true


func go_to(next: int) -> void:
	if next != place:
		place = next
		refresh()
		moved.emit()


func spoken_name() -> String:
	return names[place]


func _draw() -> void:
	for index: int in names.size():
		var rect: Rect2 = Rect2(0.0, index * (ROW + GAP), size.x, ROW)
		var is_current: bool = index == place
		if is_current:
			style.panel(self, rect, style.card, style.corner)
			style.surface(self, Rect2(rect.position + Vector2(0.0, 18.0), Vector2(MARK, ROW - 36.0)),
				style.accent, 3)
		style.text(self, rect.grow_individual(-PADDING, 0.0, -PADDING, 0.0), names[index],
			font_size(30), style.bold if is_current else style.regular,
			style.ink if is_current else style.muted, HORIZONTAL_ALIGNMENT_LEFT, true)
		if is_current and has_focus():
			style.ring(self, rect, style.corner)
