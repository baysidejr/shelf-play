class_name LiveArt
extends MediaArtCache
## Pictures from the service. Their IDs come from their content, so a saved copy is never out of date.

const FOLDER: String = "user://pictures"

var _client: CoreClient
var _folder: String


func _init(client: CoreClient, theme: Array[String], folder: String = FOLDER) -> void:
	super(theme, [folder])
	_client = client
	_folder = folder
	DirAccess.make_dir_recursive_absolute(folder)


func _start(request: Dictionary) -> void:
	var id: String = request["id"]
	if request["source"] == LIBRARY and _find(_folder, id).is_empty():
		var answer: Array = await _client.picture(id)
		if not answer.is_empty() and answer[1] in EXTENSIONS:
			var file: FileAccess = FileAccess.open(_folder.path_join("%s.part" % id), FileAccess.WRITE)
			if file != null:
				file.store_buffer(answer[0])
				file.close()
				DirAccess.rename_absolute(
					file.get_path(), _folder.path_join("%s.%s" % [id, answer[1]]))
	super(request)
