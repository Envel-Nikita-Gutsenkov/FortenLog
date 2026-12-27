use super::*;
use std::collections::BTreeSet;
use syn::{visit::Visit, Expr, ExprMethodCall, Lit};

// Inspect actual route declarations, including cfg-gated ones. Unknown registration
// styles must be reviewed rather than silently disappearing from the inventory.
#[derive(Default)]
struct Inventory(BTreeSet<String>);

impl<'ast> Visit<'ast> for Inventory {
    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        match call.method.to_string().as_str() {
            "nest" | "nest_service" | "route_service" => panic!("review nested route policy"),
            "route" => {
                let Expr::Lit(path) = &call.args[0] else {
                    panic!("expected literal route")
                };
                let Lit::Str(path) = &path.lit else {
                    panic!("expected string route")
                };
                let mut expr = &call.args[1];
                loop {
                    let (name, receiver) = match expr {
                        Expr::MethodCall(m) => (m.method.to_string(), Some(m.receiver.as_ref())),
                        Expr::Call(c) => {
                            let Expr::Path(p) = c.func.as_ref() else {
                                panic!("review route constructor")
                            };
                            (p.path.segments.last().unwrap().ident.to_string(), None)
                        }
                        _ => panic!("review handler for {}", path.value()),
                    };
                    if name != "layer" {
                        assert!(
                            matches!(name.as_str(), "get" | "post" | "put" | "delete" | "patch"),
                            "review method {name}"
                        );
                        self.0
                            .insert(format!("{} {}", name.to_uppercase(), path.value()));
                    }
                    let Some(next) = receiver else { break };
                    expr = next;
                }
            }
            _ => {}
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

#[tokio::test]
async fn reviewed_routes_enforce_anonymous_policy() {
    let mut inventory = Inventory::default();
    inventory.visit_file(&syn::parse_file(include_str!("main.rs")).unwrap());
    let policy = include_str!("route_policy.txt");
    let reviewed: BTreeSet<_> = policy
        .lines()
        .map(|line| line.split_once(' ').unwrap().1.to_owned())
        .collect();
    assert_eq!(reviewed.len(), policy.lines().count(), "duplicate policy");
    let changes: Vec<_> = inventory.0.symmetric_difference(&reviewed).collect();
    assert!(
        changes.is_empty(),
        "review src/route_policy.txt: {changes:?}"
    );

    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let (db, state) = test_state(&dir);
    let app = build_router(state);
    for line in policy.lines() {
        let (kind, route) = line.split_once(' ').unwrap();
        let (method, template) = route.split_once(' ').unwrap();
        match kind {
            "public" | "ui" | "ingest" => continue,
            "session" | "token" => (),
            _ => panic!("unknown access policy: {line}"),
        }
        if !cfg!(debug_assertions) && template == "/api/system/seed" {
            continue;
        }
        let path = template
            .split('/')
            .map(|s| if s.starts_with(':') { "1" } else { s })
            .collect::<Vec<_>>()
            .join("/");
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header("X-FortenLog-Request", "1")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{line}");
        assert!(!response.headers().contains_key("set-cookie"), "{line}");
        let body = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap();
        assert!(
            body.is_empty(),
            "unexpected anonymous response body: {line}"
        );
    }
    drop((app, db));
    std::fs::remove_dir_all(dir).unwrap();
}
