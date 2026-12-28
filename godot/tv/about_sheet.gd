class_name AboutSheet
extends Sheet
## Says whose work this app uses. The Movie Database asks for its logo and these words.

const LOGO: Texture2D = preload("res://tv/tmdb.svg")
const LOGO_SIZE: float = 96.0
const TEXT: String = """Media Center is free and open source under the MIT license.

The licenses of Godot, Rust and every library inside are in the folder "licenses" next to the program.

Missing film covers come from The Movie Database, once you add a key of your own. This product uses the TMDB API but is not endorsed or certified by TMDB."""


func _init() -> void:
	super("About Media Center", TEXT, ["Close"])
	var logo: TextureRect = TextureRect.new()
	logo.texture = LOGO
	logo.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	logo.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT
	logo.custom_minimum_size = Vector2(LOGO_SIZE, LOGO_SIZE)
	logo.size_flags_horizontal = Control.SIZE_SHRINK_BEGIN
	_text.add_sibling(logo)
