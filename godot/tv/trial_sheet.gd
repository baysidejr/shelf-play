class_name TrialSheet
extends Sheet
## Says what the remote, a controller and the tag reader send, while none of it does anything.

const MOST_LINES: int = 8
const INTRO: String = "Press any button, or tap a tag. Nothing starts while this is open."
## The service lets taps start things again after a minute without this.
const RENEW_SECONDS: float = 20.0
## Sticks and triggers report the smallest movement.
const PUSHED: float = 0.5

var lines: Array[String] = []

var _client: CoreClient
var _backs: int = 0


func _init(client: CoreClient, has_reader: bool) -> void:
	_client = client
	super("Try the remote and the reader", INTRO, ["Press Back twice to leave"])
	add_line("The reader's program answers." if has_reader
		else "Zaparoo doesn't answer, so tags can't be tried now.")


func _ready() -> void:
	super()
	var renew: Timer = Timer.new()
	renew.wait_time = RENEW_SECONDS
	renew.timeout.connect(_renew)
	add_child(renew)
	renew.start()


## Shows the newest line first.
func add_line(line: String) -> void:
	lines.push_front(line)
	lines = lines.slice(0, MOST_LINES)
	say(INTRO + "\n\n" + "\n".join(lines) + "\n".repeat(MOST_LINES - lines.size()))


## Something that a tap led to.
func hear(news: Dictionary) -> void:
	var reader: Variant = news.get("reader")
	var who: String = "Reader" if reader == null or str(reader).is_empty() else "Reader %s" % reader
	match news["kind"]:
		"checked":
			add_line("%s: a tag that starts %s" % [who, news["title"]])
		"unknown":
			add_line("%s: a tag that no title belongs to yet" % who)
		"unusable":
			add_line("%s: a tag that can't be used, because it has no number or something written on it" % who)
		"removed":
			add_line("%s: the tag was taken away" % who)


func press(input: String) -> void:
	_backs = _backs + 1 if input == "back" else 0
	if _backs == 2:
		_close(-1)


func _input(event: InputEvent) -> void:
	if event is InputEventMouse:
		return
	get_viewport().set_input_as_handled()
	var sent: String = describe(event)
	if sent.is_empty():
		return
	var does: String = MediaRemoteInput.name_of(event)
	var input: String = MediaRemoteInput.read(event)
	if does.is_empty():
		add_line("%s does nothing in Media Center" % sent)
	elif input.is_empty():
		add_line("%s is the same press again, and does not count" % sent)
	else:
		add_line("%s means %s" % [sent, input.capitalize()])
	press(input)


## What arrived, or nothing for the end of a press.
static func describe(event: InputEvent) -> String:
	if event is InputEventKey:
		var key: InputEventKey = event
		var code: Key = key.keycode if key.keycode != KEY_NONE else key.physical_keycode
		if not key.pressed or key.echo:
			return ""
		var name_of: String = OS.get_keycode_string(code)
		return "Key %s" % (name_of if not name_of.is_empty() else "without a name (%d)" % code)
	if event is InputEventJoypadButton:
		var button: InputEventJoypadButton = event
		return "Controller button %d" % button.button_index if button.pressed else ""
	if event is InputEventJoypadMotion:
		var motion: InputEventJoypadMotion = event
		return "Controller axis %d" % motion.axis if absf(motion.axis_value) > PUSHED else ""
	return ""


func _renew() -> void:
	await _client.write("/tags/trial", {}, "", HTTPClient.METHOD_PUT)
