extends SceneTree
## Run: godot --path godot --script res://preview/worker.gd -- <job.json> <result.json> [<png>]


func _initialize() -> void:
	var worker: PreviewWorker = PreviewWorker.new(self)
	await worker.run(OS.get_cmdline_user_args())
