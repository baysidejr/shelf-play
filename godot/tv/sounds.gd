class_name ThemeSounds
extends Node
## Plays the sounds of the theme on the screen. A theme names one of the sets that come with this app,
## and the owner's own files in the `sounds` folder of the library go before those.

signal played(sound: String)

const MOVE: String = "move"
## A direction in which there is nothing.
const STOP: String = "stop"
const OK: String = "ok"
const BACK: String = "back"
## A game starts.
const PLAY: String = "play"
## The theme comes on the screen.
const INTRO: String = "intro"
const ALL: Array[String] = [MOVE, STOP, OK, BACK, PLAY, INTRO]

const FOLDER: String = "res://addons/media_ui/sounds"
const KINDS: Array[String] = ["mp3", "ogg", "wav"]
## Larger files are not a sound of a menu.
const MOST_BYTES: int = 8 * 1024 * 1024
## Volumes in decibels.
const VOLUMES: Dictionary[String, float] = {"quiet": -14.0, "normal": -2.0}
## Somebody who holds a direction hears every step up to this many at once.
const VOICES: int = 3

## `off`, or a name in `VOLUMES`.
var volume: String = "normal"

var _streams: Dictionary[String, AudioStream] = {}
## For the short sounds, and for the two long ones, of which a new one ends the one before.
var _short: AudioStreamPlayer = AudioStreamPlayer.new()
var _long: AudioStreamPlayer = AudioStreamPlayer.new()


func _init() -> void:
	_short.max_polyphony = VOICES
	add_child(_short)
	add_child(_long)


## Takes the sounds of a theme. `own` is the folder for the owner's files, which may not exist.
func use(collection: String, own: String) -> void:
	_streams.clear()
	for sound: String in ALL:
		var stream: AudioStream = _own(own, sound)
		if stream == null and collection != "none":
			stream = load("%s/%s/%s.ogg" % [FOLDER, collection, sound])
		if stream != null:
			_streams[sound] = stream


## The sound that `play` would play, or `null`.
func stream_of(sound: String) -> AudioStream:
	return null if volume == "off" else _streams.get(sound)


func play(sound: String) -> void:
	var stream: AudioStream = stream_of(sound)
	if stream == null:
		return
	var player: AudioStreamPlayer = _long if sound in [PLAY, INTRO] else _short
	if player.stream != stream:
		player.stream = stream
	player.volume_db = VOLUMES[volume]
	player.play()
	played.emit(sound)


static func _own(folder: String, sound: String) -> AudioStream:
	for kind: String in KINDS:
		var path: String = folder.path_join("%s.%s" % [sound, kind])
		var file: FileAccess = FileAccess.open(path, FileAccess.READ)
		if file == null or file.get_length() > MOST_BYTES:
			continue
		var bytes: PackedByteArray = file.get_buffer(file.get_length())
		var stream: AudioStream
		match kind:
			"mp3":
				stream = AudioStreamMP3.load_from_buffer(bytes)
			"ogg":
				stream = AudioStreamOggVorbis.load_from_buffer(bytes)
			"wav":
				stream = AudioStreamWAV.load_from_buffer(bytes)
		if stream != null and stream.get_length() > 0.0:
			return stream
	return null
