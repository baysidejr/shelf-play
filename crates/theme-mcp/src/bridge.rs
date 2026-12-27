use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorData,
    GetPromptRequestParams, GetPromptResponse, GetPromptResult, Implementation, ListPromptsResult,
    ListResourcesResult, ListToolsResult, PaginatedRequestParams, PromptMessage,
    ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, ResourceContents, Role,
    ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{RoleServer, ServerHandler};
use serde_json::{Value, json};
use studio_core::client::Client;
use studio_core::{Caller, Grant, StudioError};
use tokio::sync::Mutex;

use crate::reference;

const MAX_NAME: usize = 60;

/// Answers one MCP client. The connection to the authoring service opens with the first call that
/// needs it.
pub struct Bridge {
    workspace: PathBuf,
    grants: Vec<Grant>,
    service: PathBuf,
    client: Mutex<Option<Arc<Client>>>,
}

type Context = RequestContext<RoleServer>;

#[derive(Clone, Copy)]
enum Request<'a> {
    Tool(&'a str, &'a Value),
    Assets,
}

impl Request<'_> {
    async fn run(self, client: &Client) -> Result<Value, StudioError> {
        match self {
            Self::Tool(tool, arguments) => client.call(tool, arguments).await,
            Self::Assets => Ok(json!({ "assets": client.assets().await? })),
        }
    }
}

impl Bridge {
    /// Expects `studio-core` beside this program, unless `STUDIO_CORE` names another.
    pub fn new(workspace: PathBuf, grants: Vec<Grant>) -> std::io::Result<Self> {
        let service = match std::env::var_os("STUDIO_CORE") {
            Some(path) => path.into(),
            None => std::env::current_exe()?
                .with_file_name(format!("studio-core{}", std::env::consts::EXE_SUFFIX)),
        };
        Ok(Self {
            workspace,
            grants,
            service,
            client: Mutex::new(None),
        })
    }

    async fn connect(&self, name: &str) -> Result<Arc<Client>, StudioError> {
        let mut current = self.client.lock().await;
        if let Some(client) = &*current {
            return Ok(client.clone());
        }
        let caller = Caller {
            name: name.to_owned(),
            grants: self.grants.clone(),
        };
        let service = Command::new(&self.service);
        let client = Client::connect(&self.workspace, service, &caller).await?;
        let client = Arc::new(client);
        *current = Some(client.clone());
        Ok(client)
    }

    /// Forgets a connection that stopped working, unless another call already replaced it.
    async fn disconnect(&self, broken: &Arc<Client>) {
        let mut current = self.client.lock().await;
        if current
            .as_ref()
            .is_some_and(|client| Arc::ptr_eq(client, broken))
        {
            *current = None;
        }
    }

    /// Runs a request, once more on a new connection if the service had stopped. Repeating a
    /// write is safe, because it carries its operation ID.
    async fn send(&self, name: &str, request: Request<'_>) -> Result<Value, StudioError> {
        let client = self.connect(name).await?;
        match request.run(&client).await {
            Err(error) if ["SERVICE_UNREACHABLE", "NO_SESSION"].contains(&&*error.code) => {
                self.disconnect(&client).await;
                request.run(&*self.connect(name).await?).await
            }
            result => result,
        }
    }

    async fn topic(&self, name: &str, caller: &str) -> Result<Value, StudioError> {
        if name == "assets" {
            return self.send(caller, Request::Assets).await;
        }
        reference::topic(name).ok_or_else(|| {
            StudioError::new(
                "INVALID_ARGUMENTS",
                "Choose a topic from the tool's input schema.",
            )
        })
    }

    async fn run(&self, tool: &str, arguments: Value, caller: &str) -> Result<Value, StudioError> {
        if tool != "studio_describe" {
            return self.send(caller, Request::Tool(tool, &arguments)).await;
        }
        let topic = arguments["topic"].as_str().unwrap_or_default();
        let data = self.topic(topic, caller).await?;
        Ok(json!({"ok": true, "topic": topic, "data": data}))
    }
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        let capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_prompts()
            .build();
        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new(
                "theme-studio",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(
                "Design TV themes and game histories for shelf-play. Start with studio_describe, topic \"start\".",
            )
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: Context,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(reference::TOOLS.clone()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: Context,
    ) -> Result<CallToolResponse, ErrorData> {
        if !reference::TOOLS
            .iter()
            .any(|tool| tool.name == request.name)
        {
            let message = format!("There is no tool named {:?}.", request.name);
            return Err(ErrorData::invalid_params(message, None));
        }
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        let caller = caller_name(&context);
        let result = match self.run(&request.name, arguments, &caller).await {
            Ok(mut result) => {
                let image = result.as_object_mut().and_then(|map| map.remove("image"));
                let mut reply = CallToolResult::structured(result);
                if let Some(Value::String(png)) = image {
                    reply.content.push(ContentBlock::image(png, "image/png"));
                }
                reply
            }
            Err(error) => {
                let mut result = json!(error);
                result["ok"] = false.into();
                CallToolResult::structured_error(result)
            }
        };
        Ok(result.into())
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: Context,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(reference::resources()))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: Context,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let topic = reference::resource_topic(&request.uri).ok_or_else(|| {
            let message = format!("There is no resource at {:?}.", request.uri);
            ErrorData::resource_not_found(message, None)
        })?;
        let data = self
            .topic(topic, &caller_name(&context))
            .await
            .map_err(|error| ErrorData::internal_error(error.message, None))?;
        let media_type = if topic == "start" {
            "text/markdown"
        } else {
            "application/json"
        };
        let contents = ResourceContents::text(reference::as_text(&data), request.uri)
            .with_mime_type(media_type);
        Ok(ReadResourceResult::new(vec![contents]).into())
    }

    async fn list_prompts(
        &self,
        _: Option<PaginatedRequestParams>,
        _: Context,
    ) -> Result<ListPromptsResult, ErrorData> {
        Ok(ListPromptsResult::with_all_items(reference::prompts()))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _: Context,
    ) -> Result<GetPromptResponse, ErrorData> {
        let arguments = request.arguments.unwrap_or_default();
        match reference::prompt(&request.name, &arguments) {
            Some(Ok(text)) => {
                let message = PromptMessage::new_text(Role::User, text);
                Ok(GetPromptResult::new(vec![message]).into())
            }
            Some(Err(argument)) => {
                let message = format!("The prompt needs the argument {argument:?}.");
                Err(ErrorData::invalid_params(message, None))
            }
            None => {
                let message = format!("There is no prompt named {:?}.", request.name);
                Err(ErrorData::invalid_params(message, None))
            }
        }
    }
}

/// How the client names itself, for the journal and for the designer. It proves nothing.
fn caller_name(context: &Context) -> String {
    let name = context.client_info().map(|client| client.name);
    let name: String = name
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(MAX_NAME)
        .collect();
    // Studio's own edits are recorded as "studio".
    format!("AI: {}", if name.is_empty() { "unnamed" } else { &name })
}
