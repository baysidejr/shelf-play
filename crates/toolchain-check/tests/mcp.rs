use rmcp::model::{
    ErrorData, ListToolsResult, PaginatedRequestParams, ProtocolVersion, ServerCapabilities,
    ServerConfig, Tool,
};
use rmcp::service::{ClientLifecycleMode, ClientServiceExt, RequestContext};
use rmcp::{RoleServer, ServerHandler, ServiceExt};
use serde_json::Value;

struct Catalog(Vec<Tool>);

impl ServerHandler for Catalog {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.0.clone()))
    }
}

/// The SDK must carry our tool catalog unchanged over the protocol version the spec targets.
#[tokio::test]
async fn the_pinned_sdk_serves_the_tool_catalog() {
    let mut source: Value =
        serde_json::from_str(include_str!("../../../schemas/mcp-tools.json")).unwrap();
    let source = source["tools"].take();
    let server = Catalog(serde_json::from_value(source.clone()).unwrap());

    let (server_end, client_end) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move { server.serve(server_end).await.unwrap().waiting().await });
    let lifecycle = ClientLifecycleMode::Discover {
        preferred_versions: vec![ProtocolVersion::V_2026_07_28],
    };
    let client = ().serve_with_lifecycle(client_end, lifecycle).await.unwrap();
    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(serde_json::to_value(tools).unwrap(), source);
    client.cancel().await.unwrap();
}
