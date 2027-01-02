//! Sample folders in the layouts that Steam and the GOG installers use.

use std::fs;
use std::path::{Path, PathBuf};

use domain::{Found, Provider, WorkKind};
use local_games::{
    CannotPlay, Clients, Contents, Film, Seen, film, gog_task, scan, steam_downloads,
    steam_libraries,
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn steam(&self, id: &str, name: &str, folder: &str, state: u32) {
        let text = format!(
            "\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"{state}\"\n\t\"installdir\"\t\t\"{folder}\"\n\t\"UserConfig\"\n\t{{\n\t}}\n}}\n"
        );
        self.write(&format!("steamapps/appmanifest_{id}.acf"), &text);
    }

    fn games(&self, contents: &Contents) -> (Vec<(String, String)>, bool) {
        let Seen::Games { found, complete } = scan(&self.0, contents) else {
            panic!("the folder is gone");
        };
        let found = found
            .into_iter()
            .map(|game| (game.external_id, game.relative_path));
        (found.collect(), complete)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn expected(games: &[(&str, &str)]) -> Vec<(String, String)> {
    games
        .iter()
        .map(|(id, path)| ((*id).into(), (*path).into()))
        .collect()
}

#[test]
fn steam_games_are_found_without_the_client() {
    let folder = Folder::new("steam");
    for name in [
        "Steel Sky",
        "Half Done",
        "Steamworks Shared",
        "Proton 9.0",
        "SteamVR",
    ] {
        fs::create_dir_all(folder.0.join("steamapps/common").join(name)).unwrap();
    }
    folder.steam("10", "Steel Sky", "Steel Sky", 4);
    folder.steam("11", "Half Done", "Half Done", 1026);
    folder.steam("12", "Folder is gone", "Missing", 4);
    folder.steam("13", "Leaves", "../../..", 4);
    folder.steam(
        "228980",
        "Steamworks Common Redistributables",
        "Steamworks Shared",
        4,
    );
    folder.steam("14", "Proton 9.0", "Proton 9.0", 4);
    folder.steam("250820", "appid_250820", "SteamVR", 4);
    let found = expected(&[("10", "steamapps/common/Steel Sky")]);
    assert_eq!(folder.games(&Contents::Steam), (found.clone(), true));

    // Steam is halfway through writing one, so nothing can be said about what is missing.
    folder.write(
        "steamapps/appmanifest_15.acf",
        "\"AppState\" { \"appid\" \"15",
    );
    assert_eq!(folder.games(&Contents::Steam), (found, false));
}

/// Steam writes such a name until it has looked up the real one.
#[test]
fn a_steam_game_without_a_name_is_called_what_its_folder_is_called() {
    let folder = Folder::new("placeholder");
    fs::create_dir_all(folder.0.join("steamapps/common/Orbit")).unwrap();
    folder.steam("16", "appid_16", "Orbit", 4);
    let Seen::Games { found, .. } = scan(&folder.0, &Contents::Steam) else {
        panic!("the folder is gone");
    };
    assert_eq!(found[0].title, "Orbit");
}

#[test]
fn steam_lists_every_library() {
    let folder = Folder::new("libraries");
    let list = r#""libraryfolders" {
        "0" { "path" "C:\\Program Files (x86)\\Steam" "apps" { "10" "123" } }
        "1" { "path" "/mnt/games" } }"#;
    folder.write("steamapps/libraryfolders.vdf", list);
    let expected = ["C:\\Program Files (x86)\\Steam", "/mnt/games"].map(PathBuf::from);
    assert_eq!(steam_libraries(&folder.0).unwrap(), expected);
}

#[test]
fn gog_games_are_found_without_galaxy() {
    let folder = Folder::new("gog");
    let info = |id: &str, root: &str| {
        format!("{{\"gameId\":\"{id}\",\"rootGameId\":\"{root}\",\"name\":\"N\",\"playTasks\":[]}}")
    };
    // The add-on's file comes first in the folder.
    folder.write("Steel Sky/goggame-1.info", &info("1", "2"));
    folder.write(
        "Steel Sky/goggame-2.info",
        &format!("\u{feff}{}", info("2", "2")),
    );
    folder.write(
        "Lantern.app/Contents/Resources/goggame-3.info",
        &info("3", "3"),
    );
    folder.write("Notes/readme.txt", "not a game");
    folder.write("loose.txt", "not a folder");
    let found = expected(&[("3", "Lantern.app"), ("2", "Steel Sky")]);
    assert_eq!(folder.games(&Contents::Gog), (found.clone(), true));
    folder.write("Broken/goggame-4.info", "{");
    assert_eq!(folder.games(&Contents::Gog), (found, false));
}

#[test]
fn a_registered_game_is_there_or_not() {
    let folder = Folder::new("manual");
    folder.write("steel/start.exe", "");
    let game = |path: &str| {
        Contents::Manual(Found {
            kind: WorkKind::Game,
            provider: Provider::Gog,
            external_id: "manual-1".into(),
            title: "Steel Sky".into(),
            relative_path: path.into(),
        })
    };
    assert_eq!(folder.games(&game("steel/start.exe")).0.len(), 1);
    for missing in ["steel/other.exe", "steel", "../start.exe"] {
        assert_eq!(folder.games(&game(missing)), (vec![], true), "{missing}");
    }
    let unplugged = folder.0.join("unplugged");
    for contents in [game("steel/start.exe"), Contents::Steam, Contents::Gog] {
        assert_eq!(scan(&unplugged, &contents), Seen::Gone);
    }
    // The drive is there, but Steam's folder is not.
    assert_eq!(scan(&folder.0, &Contents::Steam), Seen::Gone);
}

#[cfg(unix)]
#[test]
fn a_link_does_not_lead_out_of_the_folder() {
    let folder = Folder::new("links");
    let other = Folder::new("links-target");
    other.write("game/goggame-1.info", "{\"gameId\":\"1\",\"name\":\"N\"}");
    std::os::unix::fs::symlink(other.0.join("game"), folder.0.join("game")).unwrap();
    assert_eq!(folder.games(&Contents::Gog), (vec![], true));
}

#[test]
fn a_gog_game_says_how_it_starts() {
    let folder = Folder::new("gog-task");
    let info = |tasks: &str| {
        format!("\u{feff}{{\"gameId\":\"21\",\"name\":\"Steel\",\"playTasks\":[{tasks}]}}")
    };
    let task = |fields: &str| {
        folder.write(
            "Steel Sky/goggame-21.info",
            &info(&format!(
                "{{\"isPrimary\":true,\"type\":\"FileTask\",{fields}}}"
            )),
        );
        gog_task(&folder.0, "Steel Sky", "21")
    };
    folder.write("Steel Sky/DOSBOX/dosbox.exe", "");
    folder.write("secret.exe", "");
    // An add-on has a file of its own.
    folder.write(
        "Steel Sky/goggame-22.info",
        "{\"gameId\":\"22\",\"name\":\"Songs\"}",
    );

    let found = task(
        r#""category":"game","path":"DOSBOX\\dosbox.exe","workingDir":"DOSBOX","arguments":"-conf \"..\\a b.conf\" -c exit""#,
    )
    .unwrap();
    assert_eq!(found.program, folder.0.join("Steel Sky/DOSBOX/dosbox.exe"));
    assert_eq!(found.folder, folder.0.join("Steel Sky/DOSBOX"));
    assert_eq!(found.arguments, r#"-conf "..\a b.conf" -c exit"#);
    assert!(!found.is_launcher);
    let found = task(r#""category":"launcher","path":"DOSBOX/dosbox.exe""#).unwrap();
    assert_eq!(found.folder, folder.0.join("Steel Sky"));
    assert!(found.is_launcher);

    // Windows leaves the path as it was asked for, and finds it all the same.
    let found = task(r#""path":"dosbox\\DOSBox.exe""#).unwrap();
    assert!(found.program.is_file());

    for (fields, reason) in [
        (r#""path":"gone.exe""#, CannotPlay::Missing),
        (r#""path":"DOSBOX""#, CannotPlay::Missing),
        (r#""path":"""#, CannotPlay::Missing),
        (r#""path":"..\\secret.exe""#, CannotPlay::Unclear),
        (r#""path":"C:\\Windows\\notepad.exe""#, CannotPlay::Unclear),
        (
            r#""path":"DOSBOX/dosbox.exe","workingDir":"..""#,
            CannotPlay::Unclear,
        ),
    ] {
        assert_eq!(task(fields), Err(reason), "{fields}");
    }
    folder.write("Steel Sky/goggame-21.info", &info(""));
    let nothing = gog_task(&folder.0, "Steel Sky", "21");
    assert_eq!(nothing, Err(CannotPlay::Unclear));
    let gone = gog_task(&folder.0, "Orbit", "21");
    assert_eq!(gone, Err(CannotPlay::Missing));
}

#[test]
fn films_are_files_and_copies_of_discs() {
    let folder = Folder::new("films");
    for file in [
        "Harbor (1999)/harbor.1080p.x264.mkv",
        "Harbor (1999)/harbor.srt",
        "Harbor (1999)/Extras/interview.mkv",
        "Harbor (1999)/harbor-trailer.mp4",
        "Night.Train.mp4",
        "Series/Part One.mkv",
        "Series/Part Two.MKV",
        "DVD/Tide/VIDEO_TS/VIDEO_TS.IFO",
        "DVD/Tide/VIDEO_TS/VTS_01_1.VOB",
        "Blu-ray/Orbit/BDMV/index.bdmv",
        "Blu-ray/Orbit/BDMV/STREAM/00001.m2ts",
        ".backup-1/Half Done/VIDEO_TS/VIDEO_TS.IFO",
        "notes.txt",
    ] {
        folder.write(file, "");
    }
    let Seen::Games { found, complete } = scan(&folder.0, &Contents::Movies) else {
        panic!("the folder is gone");
    };
    assert!(complete);
    let found: Vec<_> = found
        .iter()
        .map(|film| (film.title.as_str(), film.relative_path.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("Orbit", "Blu-ray/Orbit"),
            ("Tide", "DVD/Tide"),
            ("Harbor (1999)", "Harbor (1999)/harbor.1080p.x264.mkv"),
            ("Night Train", "Night.Train.mp4"),
            ("Part One", "Series/Part One.mkv"),
            ("Part Two", "Series/Part Two.MKV"),
        ]
    );
    assert_eq!(film(&folder.0, "DVD/Tide").unwrap().1, Film::DiscFolder);
    assert_eq!(film(&folder.0, "Night.Train.mp4").unwrap().1, Film::File);
    assert_eq!(film(&folder.0, "DVD"), None);
    assert_eq!(film(&folder.0, "../films"), None);
}

fn names(folder: &Folder, copy: &Found, contents: &Contents, clients: &Clients) -> [String; 2] {
    let copies = std::slice::from_ref(copy);
    let pictures = clients.pictures(&folder.0, contents, copies).remove(0);
    [pictures.cover, pictures.backdrop].map(|file| {
        let file = file.unwrap_or_default();
        let file = file.strip_prefix(folder.0.canonicalize().unwrap());
        file.unwrap_or(Path::new(""))
            .to_string_lossy()
            .replace('\\', "/")
    })
}

#[test]
fn stores_keep_pictures_in_their_own_folders() {
    let folder = Folder::new("store-pictures");
    let real = folder.0.canonicalize().unwrap();
    for file in [
        "steam/appcache/librarycache/10/library_600x900.jpg",
        "steam/appcache/librarycache/10/library_hero.jpg",
        "steam/appcache/librarycache/11/aa/library_capsule.jpg",
        "steam/appcache/librarycache/11/bb/library_hero.jpg",
        "steam/appcache/librarycache/11/bb/library_hero_blur.jpg",
        "galaxy/123/gog/77/ab_glx_vertical_cover.webp",
        "galaxy/123/gog/77/cd_glx_bg_top_padding_7.webp",
        "galaxy/123/gog/77/ef_glx_square_icon_v2.webp",
        "galaxy/common/Cookies",
    ] {
        folder.write(file, "");
    }
    let clients = Clients {
        steam: vec![real.join("steam")],
        galaxy: Some(real.join("galaxy")),
    };
    let copy = |provider, id: &str| Found {
        kind: WorkKind::Game,
        provider,
        external_id: id.into(),
        title: "Any".into(),
        relative_path: "any".into(),
    };
    let steam = |id| {
        names(
            &folder,
            &copy(Provider::Steam, id),
            &Contents::Steam,
            &clients,
        )
    };
    let cache = "steam/appcache/librarycache";
    assert_eq!(
        steam("10"),
        ["library_600x900", "library_hero"].map(|name| format!("{cache}/10/{name}.jpg"))
    );
    assert_eq!(
        steam("11"),
        ["aa/library_capsule", "bb/library_hero"].map(|name| format!("{cache}/11/{name}.jpg"))
    );
    assert_eq!(steam("12"), ["", ""]);
    let gog = names(
        &folder,
        &copy(Provider::Gog, "77"),
        &Contents::Gog,
        &clients,
    );
    assert_eq!(
        gog,
        ["ab_glx_vertical_cover", "cd_glx_bg_top_padding_7"]
            .map(|name| format!("galaxy/123/gog/77/{name}.webp"))
    );
}

#[test]
fn films_have_pictures_next_to_them() {
    let folder = Folder::new("film-pictures");
    for file in [
        "Harbor (1999)/harbor.1080p.mkv",
        "Harbor (1999)/Poster.JPG",
        "Harbor (1999)/fanart.jpg",
        "Lantern/BDMV/index.bdmv",
        "Lantern/folder.png",
        "Pair/one.mkv",
        "Pair/one-poster.webp",
        "Pair/two.mkv",
        "Pair/poster.jpg",
        "Loose.mp4",
        "Loose.jpg",
        "poster.jpg",
    ] {
        folder.write(file, "");
    }
    let Seen::Games { found, .. } = scan(&folder.0, &Contents::Movies) else {
        panic!("the folder is gone");
    };
    let pictures: Vec<(String, [String; 2])> = found
        .iter()
        .map(|film| {
            let pictures = names(&folder, film, &Contents::Movies, &Clients::default());
            (film.title.clone(), pictures)
        })
        .collect();
    let expected = [
        (
            "Harbor (1999)",
            ["Harbor (1999)/Poster.JPG", "Harbor (1999)/fanart.jpg"],
        ),
        ("Lantern", ["Lantern/folder.png", ""]),
        ("Loose", ["Loose.jpg", ""]),
        // The picture of a folder says nothing about one of its two films.
        ("one", ["Pair/one-poster.webp", ""]),
        ("two", ["", ""]),
    ];
    assert_eq!(
        pictures,
        expected.map(|(title, files)| (title.to_owned(), files.map(str::to_owned)))
    );
}

#[test]
fn steam_says_how_far_a_download_is() {
    let folder = Folder::new("downloads");
    folder.steam("10", "Here", "Here", 4);
    folder.steam("20", "Begins", "Begins", 1026);
    folder.steam(
        "228980",
        "Steamworks Common Redistributables",
        "Shared",
        1026,
    );
    let text = r#""AppState" { "appid" "30" "name" "appid_30" "StateFlags" "1026"
        "installdir" "Half Way" "BytesToDownload" "400" "BytesDownloaded" "200" }"#;
    folder.write("steamapps/appmanifest_30.acf", text);
    let all = steam_downloads(&folder.0).into_iter();
    let all: Vec<_> = all
        .map(|one| (one.external_id, one.title, one.percent))
        .collect();
    assert_eq!(
        all,
        [
            ("20".into(), "Begins".into(), None),
            ("30".into(), "Half Way".into(), Some(50))
        ]
    );
}
