//! Adds files to a repository at GitHub with the owner's key, in one step. Whoever may not change the
//! repository makes a pull request from a copy of their own. See <https://docs.github.com/en/rest/git>.

use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};

use crate::shared::SharedError;

const BRANCH: &str = "main";
/// GitHub makes the copy after it has answered.
const TRIES: usize = 8;
const PAUSE: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub struct NewFile {
    pub path: String,
    /// The name of the game.
    pub title: String,
    pub text: String,
}

#[derive(Debug)]
pub struct Added {
    /// The files that were not there before.
    pub paths: HashSet<String>,
    /// Where to look at the change.
    pub address: String,
    /// Somebody has to accept it first.
    pub waits: bool,
}

pub struct GitHub<'a> {
    client: Client,
    api: &'a str,
    repository: &'a str,
    key: &'a str,
}

impl<'a> GitHub<'a> {
    pub fn new(client: Client, api: &'a str, repository: &'a str, key: &'a str) -> Self {
        Self {
            client,
            api,
            repository,
            key,
        }
    }

    pub async fn add(&self, files: Vec<NewFile>) -> Result<Added, SharedError> {
        let me = self.read("/user").await?;
        let name = text(&me["login"])?;
        let there = self.read(&format!("/repos/{}", self.repository)).await?;
        // What GitHub says here is about the person or about the key, depending on the kind of key. The owner
        // may always change it, and can't make a copy of it.
        let owner = self.repository.split('/').next().unwrap_or_default();
        let may_change = there["permissions"]["push"] == true || name.eq_ignore_ascii_case(owner);
        let result = self.change(&me, name, may_change, files).await;
        result.map_err(|error| match error {
            SharedError::Forbidden if may_change => SharedError::MayNotChange,
            error => error,
        })
    }

    async fn change(
        &self,
        me: &Value,
        name: &str,
        may_change: bool,
        mut files: Vec<NewFile>,
    ) -> Result<Added, SharedError> {
        let place = if may_change {
            self.repository.to_owned()
        } else {
            self.copy().await?
        };
        let last = self.last_change(&place).await?;
        let commit = self
            .read(&format!("/repos/{place}/git/commits/{last}"))
            .await?;
        let tree = text(&commit["tree"]["sha"])?;
        let known = format!("/repos/{place}/git/trees/{tree}?recursive=1");
        let known = self.read(&known).await?;
        let known: HashSet<&str> = known["tree"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|file| file["path"].as_str())
            .collect();
        files.retain(|file| !known.contains(file.path.as_str()));
        let title = match files.as_slice() {
            [] => return Err(SharedError::Known),
            [one] => format!("Add the timeline of {}", one.title),
            more => format!("Add {} timelines", more.len()),
        };
        let new: Vec<_> = files
            .iter()
            .map(|file| json!({"path": file.path, "mode": "100644", "type": "blob", "content": file.text}))
            .collect();
        let tree = json!({"base_tree": tree, "tree": new});
        let tree = self.send(&place, "git/trees", &tree).await?;
        // The owner's email address stays out of a public place.
        let person = json!({"name": name,
            "email": format!("{}+{name}@users.noreply.github.com", me["id"])});
        let commit = json!({"message": title, "tree": tree["sha"], "parents": [last],
            "author": person, "committer": person});
        let commit = self.send(&place, "git/commits", &commit).await?;
        let paths = files.iter().map(|file| file.path.clone()).collect();
        if may_change {
            let change = json!({"sha": commit["sha"]});
            let path = format!("/repos/{place}/git/refs/heads/{BRANCH}");
            self.ask(Method::PATCH, &path, Some(&change)).await?;
            return Ok(Added {
                paths,
                address: text(&commit["html_url"])?.into(),
                waits: false,
            });
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let branch = format!("timelines-{}", now.unwrap_or_default().as_secs());
        let new = json!({"ref": format!("refs/heads/{branch}"), "sha": commit["sha"]});
        self.send(&place, "git/refs", &new).await?;
        let games: Vec<_> = files
            .iter()
            .map(|file| format!("- {}", file.title))
            .collect();
        let request = json!({"title": title, "head": format!("{name}:{branch}"), "base": BRANCH,
            "body": format!("{}\n\nShared from Media Center.", games.join("\n"))});
        let request = self.send(self.repository, "pulls", &request).await?;
        Ok(Added {
            paths,
            address: text(&request["html_url"])?.into(),
            waits: true,
        })
    }

    /// The owner's copy of the repository, with everything that is new in it.
    async fn copy(&self) -> Result<String, SharedError> {
        let only = json!({"default_branch_only": true});
        let copy = self.send(self.repository, "forks", &only).await?;
        let copy = text(&copy["full_name"])?.to_owned();
        for _ in 1..TRIES {
            if self.last_change(&copy).await.is_ok() {
                break;
            }
            tokio::time::sleep(PAUSE).await;
        }
        let branch = json!({"branch": BRANCH});
        self.send(&copy, "merge-upstream", &branch).await?;
        Ok(copy)
    }

    async fn last_change(&self, place: &str) -> Result<String, SharedError> {
        let path = format!("/repos/{place}/git/ref/heads/{BRANCH}");
        let branch = self.read(&path).await?;
        Ok(text(&branch["object"]["sha"])?.into())
    }

    async fn read(&self, path: &str) -> Result<Value, SharedError> {
        self.ask(Method::GET, path, None).await
    }

    async fn send(&self, place: &str, what: &str, body: &Value) -> Result<Value, SharedError> {
        let path = format!("/repos/{place}/{what}");
        self.ask(Method::POST, &path, Some(body)).await
    }

    async fn ask(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, SharedError> {
        let request = self.client.request(method, format!("{}{path}", self.api));
        let mut request = request
            .bearer_auth(self.key)
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28");
        if let Some(body) = body {
            request = request.json(body);
        }
        let answer = request.send().await?;
        match answer.status() {
            status if status.is_success() => Ok(answer.json().await?),
            StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY => Err(SharedError::NotTaken),
            status => Err(SharedError::of_status(status)),
        }
    }
}

fn text(value: &Value) -> Result<&str, SharedError> {
    value.as_str().ok_or(SharedError::NotTaken)
}
