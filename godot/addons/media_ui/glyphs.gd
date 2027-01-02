@tool
class_name MediaGlyphs
extends RefCounted
## The built-in icons. They are drawn, so they are sharp at every size and take any color.

## What a button shows when its theme names no glyph.
const OF_ACTION: Dictionary[String, String] = {
	"launch_selection": "play", "play_event": "play", "open_next": "next", "open_home": "home",
	"open_games": "games", "open_movies": "movies", "open_history": "history",
	"open_event": "history", "open_store": "store", "open_disc": "disc",
	"open_cartridges": "cartridge", "open_settings": "settings", "shuffle": "shuffle",
}


## `reach` is half the width of the icon.
static func paint(canvas: CanvasItem, glyph: String, center: Vector2, reach: float, color: Color) -> void:
	var pen: float = maxf(2.0, reach * 0.2)
	match glyph:
		"play", "next":
			# The triangle is nudged right so it looks centered.
			_fill(canvas, center, reach, [-0.7, -1.0, 1.1, 0.0, -0.7, 1.0], color)
			if glyph == "next":
				_box(canvas, center, reach, Rect2(1.1, -1.0, 0.25, 2.0), color)
		"download":
			_box(canvas, center, reach, Rect2(-0.16, -1.0, 0.32, 0.9), color)
			_fill(canvas, center, reach, [-0.6, -0.2, 0.6, -0.2, 0.0, 0.5], color)
			_box(canvas, center, reach, Rect2(-0.85, 0.72, 1.7, 0.22), color)
		"disc":
			canvas.draw_circle(center, reach * 0.9, color, false, pen, true)
			canvas.draw_circle(center, reach * 0.22, color, true, -1.0, true)
			canvas.draw_arc(center, reach * 0.56, -PI * 0.45, -PI * 0.05, 12, color, pen * 0.7, true)
		"cartridge":
			_line(canvas, center, reach, [-0.75, 0.0, -0.75, -0.95, 0.4, -0.95, 0.75, -0.6, 0.75, 0.95,
				-0.75, 0.95, -0.75, 0.0], color, pen)
			_box(canvas, center, reach, Rect2(-0.4, -0.55, 0.75, 0.6), color)
			for x: float in [-0.4, -0.08, 0.24]:
				_box(canvas, center, reach, Rect2(x, 0.45, 0.16, 0.3), color)
		"settings":
			for tooth: int in 8:
				var way: Vector2 = Vector2.from_angle(tooth * PI / 4.0)
				canvas.draw_line(center + way * reach * 0.6, center + way * reach, color, pen * 1.5, true)
			canvas.draw_circle(center, reach * 0.55, color, false, pen * 1.5, true)
		"history":
			canvas.draw_circle(center, reach * 0.9, color, false, pen, true)
			_line(canvas, center, reach, [0.0, -0.5, 0.0, 0.05, 0.4, 0.3], color, pen)
		"home":
			_fill(canvas, center, reach, [0.0, -0.95, 1.05, 0.05, 0.72, 0.05, 0.72, 0.9, 0.22, 0.9,
				0.22, 0.3, -0.22, 0.3, -0.22, 0.9, -0.72, 0.9, -0.72, 0.05, -1.05, 0.05], color)
		"games":
			_line(canvas, center, reach, [0.0, -0.5, 0.55, -0.5, 0.85, -0.2, 1.0, 0.55, 0.75, 0.7,
				0.4, 0.25, -0.4, 0.25, -0.75, 0.7, -1.0, 0.55, -0.85, -0.2, -0.55, -0.5, 0.0, -0.5],
				color, pen)
			_box(canvas, center, reach, Rect2(-0.62, -0.2, 0.4, 0.14), color)
			_box(canvas, center, reach, Rect2(-0.49, -0.33, 0.14, 0.4), color)
			canvas.draw_circle(center + Vector2(0.45, -0.13) * reach, reach * 0.13, color, true, -1.0, true)
		"movies":
			_line(canvas, center, reach, [0.0, -0.7, 0.95, -0.7, 0.95, 0.7, -0.95, 0.7, -0.95, -0.7,
				0.0, -0.7], color, pen)
			_fill(canvas, center, reach, [-0.25, -0.38, 0.42, 0.0, -0.25, 0.38], color)
		"store":
			_fill(canvas, center, reach, [-0.75, -0.35, 0.75, -0.35, 0.9, 0.95, -0.9, 0.95], color)
			canvas.draw_arc(center + Vector2(0.0, -0.35) * reach, reach * 0.4, PI, TAU, 16, color, pen, true)
		"search":
			canvas.draw_circle(center + Vector2(-0.2, -0.2) * reach, reach * 0.6, color, false, pen, true)
			_line(canvas, center, reach, [0.25, 0.25, 0.9, 0.9], color, pen * 1.3)
		"shuffle":
			_line(canvas, center, reach, [-1.0, 0.5, -0.5, 0.5, 0.4, -0.5, 0.75, -0.5], color, pen)
			_line(canvas, center, reach, [-1.0, -0.5, -0.5, -0.5, 0.4, 0.5, 0.75, 0.5], color, pen)
			_fill(canvas, center, reach, [0.65, -0.85, 1.05, -0.5, 0.65, -0.15], color)
			_fill(canvas, center, reach, [0.65, 0.15, 1.05, 0.5, 0.65, 0.85], color)
		"power":
			canvas.draw_arc(center, reach * 0.8, -PI * 0.3, PI * 1.3, 32, color, pen, true)
			_line(canvas, center, reach, [0.0, -1.0, 0.0, -0.1], color, pen)


static func _points(center: Vector2, reach: float, numbers: Array[float]) -> PackedVector2Array:
	var points: PackedVector2Array = []
	for index: int in range(0, numbers.size(), 2):
		points.append(center + Vector2(numbers[index], numbers[index + 1]) * reach)
	return points


static func _fill(
	canvas: CanvasItem, center: Vector2, reach: float, numbers: Array[float], color: Color
) -> void:
	var points: PackedVector2Array = _points(center, reach, numbers)
	canvas.draw_colored_polygon(points, color)
	points.append(points[0])
	# Filled shapes have hard edges without this.
	canvas.draw_polyline(points, color, 1.0, true)


static func _line(canvas: CanvasItem, center: Vector2, reach: float, numbers: Array[float],
	color: Color, pen: float
) -> void:
	canvas.draw_polyline(_points(center, reach, numbers), color, pen, true)


static func _box(canvas: CanvasItem, center: Vector2, reach: float, box: Rect2, color: Color) -> void:
	canvas.draw_rect(Rect2(center + box.position * reach, box.size * reach), color)
