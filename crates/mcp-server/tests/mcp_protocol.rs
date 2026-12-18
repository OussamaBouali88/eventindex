//! End-to-end MCP protocol tests: a real rmcp client talks to the server over
//! an in-memory duplex pipe (the same framing as stdio).

use eventindex_mcp::{policy_with_extra_blocks, EventIndexMcp};
use rmcp::{
    model::{CallToolRequestParams, CallToolResult, ClientConfig},
    service::RunningService,
    ClientHandler, RoleClient, ServiceExt,
};
use serde_json::{json, Value};

#[derive(Debug, Clone, Default)]
struct TestClient;

impl ClientHandler for TestClient {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

async fn connect(server: EventIndexMcp) -> RunningService<RoleClient, TestClient> {
    let (server_io, client_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("server start");
        let _ = running.waiting().await;
    });
    TestClient.serve(client_io).await.expect("client connect")
}

async fn call(
    client: &RunningService<RoleClient, TestClient>,
    name: &'static str,
    args: Value,
) -> CallToolResult {
    let mut params = CallToolRequestParams::new(name);
    if let Value::Object(map) = args {
        params = params.with_arguments(map);
    }
    client.call_tool(params).await.expect("call_tool")
}

fn structured(r: &CallToolResult) -> &Value {
    r.structured_content
        .as_ref()
        .expect("structured content present")
}

#[tokio::test]
async fn advertises_all_tools_as_read_only() {
    let client = connect(EventIndexMcp::default()).await;
    let tools = client.list_all_tools().await.unwrap();
    let mut names: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            "check_order_compliance",
            "get_compliance_policy",
            "get_market_snapshot",
            "get_portfolio",
            "get_portfolio_summary",
            "get_unhedged_exposures",
            "list_hedgers",
            "list_surfaces",
            "simulate_hedge_scenario",
        ]
    );
    for t in &tools {
        let ann = t.annotations.as_ref().expect("annotations");
        assert_eq!(
            ann.read_only_hint,
            Some(true),
            "{} must be read-only",
            t.name
        );
        assert!(t.description.as_ref().is_some_and(|d| !d.is_empty()));
    }
    let info = client.peer_info().expect("server info");
    assert_eq!(
        info.server_info.as_ref().map(|i| i.name.as_str()),
        Some("eventindex-mcp")
    );
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn surfaces_hedgers_and_portfolio() {
    let client = connect(EventIndexMcp::default()).await;

    let surfaces = call(&client, "list_surfaces", json!({})).await;
    let list = structured(&surfaces)["surfaces"].as_array().unwrap();
    assert_eq!(list.len(), 5);
    assert!(list
        .iter()
        .any(|s| s["surface_id"] == "FDA-APPROVAL-XYZ-2025"));

    let snap = call(
        &client,
        "get_market_snapshot",
        json!({"surface_id": "FDA-APPROVAL-XYZ-2025"}),
    )
    .await;
    assert_eq!(structured(&snap)["best_bid"], json!(0.62));
    assert_eq!(structured(&snap)["best_ask"], json!(0.65));

    let hedgers = call(&client, "list_hedgers", json!({})).await;
    assert_eq!(structured(&hedgers)["hedgers"], json!(["HEDGE-PHARMA-001"]));

    let summary = call(
        &client,
        "get_portfolio_summary",
        json!({"hedger_id": "HEDGE-PHARMA-001"}),
    )
    .await;
    let s = structured(&summary);
    assert_eq!(s["total_positions"], json!(3));
    assert_eq!(s["unhedged_count"], json!(2));
    // 5,000,000 * 0.4 + 2,500,000 * 0.6
    assert_eq!(s["unhedged_value"].as_f64().unwrap(), 3_500_000.0);

    let exposures = call(
        &client,
        "get_unhedged_exposures",
        json!({"hedger_id": "HEDGE-PHARMA-001"}),
    )
    .await;
    assert_eq!(
        structured(&exposures)["exposures"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let portfolio = call(
        &client,
        "get_portfolio",
        json!({"hedger_id": "HEDGE-PHARMA-001"}),
    )
    .await;
    assert!(structured(&portfolio)["crr_metrics"].is_object());

    client.cancel().await.unwrap();
}

#[tokio::test]
async fn unknown_ids_are_tool_errors_not_protocol_errors() {
    let client = connect(EventIndexMcp::default()).await;
    let r = call(&client, "get_portfolio", json!({"hedger_id": "NOPE"})).await;
    assert_eq!(r.is_error, Some(true));
    let text = r.content[0].as_text().unwrap().text.clone();
    assert!(text.contains("NOPE"));
    client.cancel().await.unwrap();
}

fn order(overrides: Value) -> Value {
    let mut base = json!({
        "hedger_id": "HEDGE-PHARMA-001",
        "jurisdiction": "US",
        "tier": "tier1",
        "surface_id": "FDA-APPROVAL-XYZ-2025",
        "taxonomy": "regulatory",
        "quantity": 1000,
        "notional_usd": 630000.0
    });
    for (k, v) in overrides.as_object().unwrap() {
        base[k] = v.clone();
    }
    base
}

#[tokio::test]
async fn compliance_decisions_follow_the_policy_graph() {
    let client = connect(EventIndexMcp::default()).await;

    let ok = call(&client, "check_order_compliance", order(json!({}))).await;
    let ok = structured(&ok);
    assert_eq!(ok["approved"], json!(true));
    assert_eq!(ok["decision"], json!("Approved"));
    assert_eq!(ok["jurisdiction_rule_found"], json!(true));

    let sports = call(
        &client,
        "check_order_compliance",
        order(json!({"taxonomy": "sports"})),
    )
    .await;
    let sports = structured(&sports);
    assert_eq!(sports["approved"], json!(false));
    assert_eq!(
        sports["violations"][0]["violation_type"],
        json!("TaxonomyBlock")
    );

    let retail = call(
        &client,
        "check_order_compliance",
        order(json!({"jurisdiction": "gb", "is_retail": true})),
    )
    .await;
    assert_eq!(
        structured(&retail)["violations"][0]["violation_type"],
        json!("RetailBlock")
    );

    let limit = call(
        &client,
        "check_order_compliance",
        order(json!({"quantity": 20000})),
    )
    .await;
    assert_eq!(
        structured(&limit)["violations"][0]["violation_type"],
        json!("PositionLimitExceeded")
    );

    let exec = call(
        &client,
        "check_order_compliance",
        order(json!({"roles": ["executive"]})),
    )
    .await;
    assert_eq!(structured(&exec)["decision"], json!("RequiresAttestation"));
    let attested = call(
        &client,
        "check_order_compliance",
        order(json!({"roles": ["executive"], "has_mnpi_attestation": true})),
    )
    .await;
    assert_eq!(structured(&attested)["approved"], json!(true));

    let unknown = call(
        &client,
        "check_order_compliance",
        order(json!({"jurisdiction": "UK"})),
    )
    .await;
    assert_eq!(
        structured(&unknown)["jurisdiction_rule_found"],
        json!(false)
    );
    assert_eq!(structured(&unknown)["approved"], json!(false));
    assert_eq!(
        structured(&unknown)["violations"][0]["violation_type"],
        json!("UnknownJurisdiction")
    );
    assert!(structured(&unknown)["note"]
        .as_str()
        .unwrap()
        .contains("GB"));

    client.cancel().await.unwrap();
}

#[tokio::test]
async fn config_blocked_taxonomies_extend_the_policy() {
    let client = connect(EventIndexMcp::new(policy_with_extra_blocks([
        "crime", "Lottery",
    ])))
    .await;
    let r = call(
        &client,
        "check_order_compliance",
        order(json!({"taxonomy": "lottery"})),
    )
    .await;
    assert_eq!(structured(&r)["approved"], json!(false));
    let policy = call(&client, "get_compliance_policy", json!({})).await;
    let blocked = structured(&policy)["blocked_taxonomies"]
        .as_array()
        .unwrap()
        .clone();
    assert!(blocked.contains(&json!("crime")));
    assert!(blocked.contains(&json!("sports")));
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn invalid_compliance_params_are_rejected() {
    let client = connect(EventIndexMcp::default()).await;
    let mut params = CallToolRequestParams::new("check_order_compliance");
    params = params.with_arguments(
        order(json!({"tier": "platinum"}))
            .as_object()
            .unwrap()
            .clone(),
    );
    assert!(client.call_tool(params).await.is_err());
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn hedge_simulation_is_reproducible_and_reduces_variance() {
    let client = connect(EventIndexMcp::default()).await;
    let args = json!({
        "base_revenue": 120000000.0,
        "base_costs": 95000000.0,
        "risk_events": [{
            "name": "FDA approval slips one quarter",
            "probability": 0.35,
            "impact_min": 2000000.0,
            "impact_mode": 5000000.0,
            "impact_max": 9000000.0,
            "hedge_effectiveness": 0.8,
            "hedge_cost": 400000.0,
            "surface_id": "FDA-APPROVAL-XYZ-2025"
        }],
        "num_simulations": 5000,
        "seed": 7
    });
    let a = call(&client, "simulate_hedge_scenario", args.clone()).await;
    let b = call(&client, "simulate_hedge_scenario", args).await;
    let (a, b) = (structured(&a), structured(&b));
    assert_eq!(
        a["base_case"]["expected_value"],
        b["base_case"]["expected_value"]
    );
    assert!(
        a["hedged_case"]["std_deviation"].as_f64().unwrap()
            < a["base_case"]["std_deviation"].as_f64().unwrap()
    );
    assert!(a["variance_reduction"].as_f64().unwrap() > 0.0);
    assert_eq!(a["monte_carlo_stats"]["num_simulations"], json!(5000));

    // prob_miss_budget is measured against the budget (120M - 95M), the same
    // threshold for both cases, so an effective hedge never raises it (#6).
    let base_miss = a["base_case"]["prob_miss_budget"].as_f64().unwrap();
    let hedged_miss = a["hedged_case"]["prob_miss_budget"].as_f64().unwrap();
    assert!(
        hedged_miss <= base_miss,
        "hedged {hedged_miss} > unhedged {base_miss}"
    );
    // Every path where the event occurs falls below budget; no other path does.
    assert!((base_miss - 0.35).abs() < 0.03, "unhedged {base_miss}");

    // Empty risk list is an invalid-params protocol error.
    let mut p = CallToolRequestParams::new("simulate_hedge_scenario");
    p = p.with_arguments(
        json!({"base_revenue": 1.0, "base_costs": 1.0, "risk_events": []})
            .as_object()
            .unwrap()
            .clone(),
    );
    assert!(client.call_tool(p).await.is_err());
    client.cancel().await.unwrap();
}
