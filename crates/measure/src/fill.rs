//! A made-up library.

use std::fs::{self, File};
use std::path::Path;

use domain::{Found, Pictures, Provider, WorkKind};
use installer::Installer;
use library::{Filter, Library, Shown};
use packaging::Kind;
use serde_json::{Value, json};

use crate::Result;

const GAMES: usize = 80_000;
const FILMS: usize = 20_000;
pub const TITLES: usize = GAMES + FILMS;
/// Games with a cover of their own.
const COVERS: usize = 300;
const IN_ONE_FOLDER: usize = 500;
/// The last film that a scan finds.
pub const LAST: &str = "Film%2019999";

/// Games go straight into the library. The service finds the films by itself later.
pub async fn fill(programs: &Path, folder: &Path, data: &Path) -> Result<()> {
    let read = |file: &str| -> Result<Value> {
        let path = programs.join(file);
        let bytes = fs::read(&path).map_err(|_| {
            format!(
                "{} is missing. Run the program in the folder of a finished build",
                path.display()
            )
        })?;
        Ok(serde_json::from_slice(&bytes)?)
    };
    let films = folder.join("films");
    for number in 0..FILMS {
        let part = films.join(format!("{:03}", number / IN_ONE_FOLDER));
        if number % IN_ONE_FOLDER == 0 {
            fs::create_dir_all(&part)?;
        }
        File::create(part.join(format!("Film {number:05}.mkv")))?;
    }
    fs::create_dir_all(data)?;
    let roots = json!([{"name": "films", "path": films, "contents": "movies"}]);
    fs::write(data.join("roots.json"), roots.to_string())?;

    let mut library = Library::open(data).await?;
    let games: Vec<Found> = (0..GAMES).map(game).collect();
    let mut scan = library.begin_scan("games").await?;
    for part in games.chunks(5_000) {
        library.record(&mut scan, part).await?;
    }
    library.finish_scan(scan).await?;

    let first = library.browse(&Filter::default(), None, COVERS).await?;
    let covers = folder.join("covers");
    fs::create_dir_all(&covers)?;
    let samples: Vec<_> =
        fs::read_dir(programs.join("fixtures/art"))?.collect::<std::io::Result<_>>()?;
    let mut shown = Vec::new();
    for (number, card) in first.cards.iter().enumerate() {
        let mut picture = fs::read(samples[number % samples.len()].path())?;
        // The same picture in another file, so that the TV app has to read each one.
        picture.extend(number.to_le_bytes());
        let cover = covers.join(format!("{number}.webp"));
        fs::write(&cover, picture)?;
        let found = &games[number_in(&card.title)];
        shown.push(Shown {
            provider: found.provider,
            external_id: found.external_id.clone(),
            pictures: Pictures {
                cover: Some(cover),
                backdrop: None,
            },
        });
    }
    library.show_pictures(&shown).await?;

    let mut story = read("stories/steel-story.json")?;
    story["workId"] = json!(first.cards[0].id);
    let package = folder.join("story.shelf");
    let write = |kind, id: &str, document: &Value, path: &Path| -> Result<()> {
        packaging::write(kind, id, 1, document, &[], File::create(path)?)?;
        Ok(())
    };
    write(Kind::History, "steel-story", &story, &package)?;
    library.publish(&package, None).await?;
    drop(library);
    let mut installer = Installer::open(&data.join("appearance"))?;
    for theme in ["stadia", "column"] {
        let package = folder.join(format!("{theme}.package"));
        write(
            Kind::Theme,
            theme,
            &read(&format!("themes/{theme}.theme.json"))?,
            &package,
        )?;
        installer.install(&package, |_| Ok(()))?;
    }
    Ok(())
}

/// Numbers in the titles are mixed, so that new titles come in between others.
fn game(number: usize) -> Found {
    Found {
        kind: WorkKind::Game,
        provider: if number.is_multiple_of(2) {
            Provider::Gog
        } else {
            Provider::Steam
        },
        external_id: number.to_string(),
        title: format!("Game {:05}", mixed(number)),
        relative_path: format!("Game {number}"),
    }
}

/// Has no factor in common with the number of games, so no title comes twice.
const STEP: usize = 7_919;

fn mixed(number: usize) -> usize {
    number * STEP % GAMES
}

fn number_in(title: &str) -> usize {
    let wanted: usize = title.trim_start_matches("Game ").parse().unwrap_or(0);
    (0..GAMES)
        .find(|number| mixed(*number) == wanted)
        .unwrap_or(0)
}
