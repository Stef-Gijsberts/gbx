// SPDX-License-Identifier: MIT

use std::fmt::Write as _;

use futures_util::{stream, StreamExt};

use super::*;

type Fields = HashMap<String, String>;

fn html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

fn field<'a>(fields: &'a Fields, key: &str) -> &'a str {
    fields.get(key).map_or("", String::as_str)
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub(super) fn page_url<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs.into_iter().filter(|(_, value)| !value.is_empty()))
        .finish();
    if query.is_empty() {
        "/".into()
    } else {
        format!("/?{query}")
    }
}

fn segment(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

fn link(url: &str, title: &str) -> String {
    format!("<a href=\"{}\">{}</a>", html(url), html(title))
}

fn tab(url: &str, title: &str, current: bool) -> String {
    if current {
        format!("<a href=\"{}\" aria-current=\"page\">{}</a>", html(url), html(title))
    } else {
        link(url, title)
    }
}

fn pending(item: &Value) -> impl Iterator<Item = &Value> {
    list(&item["branches"])
        .iter()
        .filter(move |b| b["ahead"].as_u64().unwrap_or(0) > 0
            && !(item.get("issue").is_some() && b["branch"] == "wip"))
}

fn pending_branches(item: &Value) -> usize {
    pending(item).count()
}

fn review_url(item: &Value) -> String {
    let mut branches = pending(item);
    let branch = match (branches.next(), branches.next()) {
        (Some(only), None) => text(only, "branch"),
        _ => "",
    };
    page_url([
        ("project", text(item, "project")),
        ("sandbox", text(item, "name")),
        ("view", "review"),
        ("branch", branch),
    ])
}

fn state_label(item: &Value) -> String {
    let state = item["state"].as_str().unwrap_or_else(|| text(item, "status"));
    let tone = match state {
        "running" | "working" | "merging" => "live",
        "review" | "waiting" | "starting" => "attention",
        "failed" => "failed",
        _ => "idle",
    };
    format!("<span class=\"state {tone}\">{}</span>", html(state))
}

fn merge_badge(count: usize) -> String {
    if count == 0 {
        return String::new();
    }
    let noun = if count == 1 { "branch" } else { "branches" };
    format!("<span class=\"pending\" title=\"{count} unmerged {noun}\">{count} to merge</span>")
}

fn item_menu(item: &Value, sandbox: bool) -> String {
    let (project, name, label, entries) = if sandbox {
        (text(item, "project"), text(item, "name"), text(item, "label"), sidebar::SANDBOX)
    } else {
        (text(item, "path"), "", text(item, "name"), sidebar::PROJECT)
    };
    let mut out = format!(
        r#"<details class="item-menu"><summary aria-label="Actions for {}" title="Actions">⋯</summary><div>"#,
        html(label)
    );
    for &(view, title) in entries {
        let url = if view == "review" {
            review_url(item)
        } else {
            page_url([("project", project), ("sandbox", name), ("view", view)])
        };
        let title = match view {
            "queue" if item["paused"] == true => "Resume queue",
            "queue" => "Pause queue",
            "power" if item["status"] == "running" => "Stop sandbox",
            "power" => "Start sandbox",
            _ => title,
        };
        out.push_str(&link(&url, title));
    }
    out.push_str("</div></details>");
    out
}

fn navigation(projects: &[Value], items: &[Value], project: &str, sandbox: &str) -> String {
    let mut nav = String::from("<aside><nav aria-label=\"Projects\"><h2>Projects</h2><ul>");
    for item in projects {
        let path = text(item, "path");
        let mut reviews = items.iter()
            .filter(|s| text(s, "project") == path && pending_branches(s) > 0);
        let badge = if let Some(first) = reviews.next() {
            let others: usize = reviews.map(pending_branches).sum();
            let count = pending_branches(first) + others;
            let target = if others == 0 {
                review_url(first)
            } else {
                page_url([("project", path)])
            };
            format!(
                r#"<a class="review" href="{}" aria-label="Review {} · {count} to merge">{}</a>"#,
                html(&target), html(text(item, "name")), merge_badge(count)
            )
        } else {
            String::new()
        };
        let current = if path == project { " aria-current=\"true\"" } else { "" };
        let _ = write!(
            nav,
            "<li><a href=\"{}\" title=\"{}\"{current}><strong>{}</strong></a>{badge}{}</li>",
            html(&page_url([("project", path)])),
            html(path),
            html(text(item, "name")),
            item_menu(item, false)
        );
    }
    let _ = write!(
        nav,
        "</ul></nav><details><summary>Add project</summary>{}{}</details></aside>",
        form_as(
            "primary",
            "add-project",
            &[],
            "<label>Repository path <input name=\"path\" required></label>",
            "Add project"
        ),
        link("/?view=repositories", "Find repositories")
    );
    nav.push_str("<aside class=\"sandboxes\"><nav aria-label=\"Sandboxes\"><h2>Sandboxes</h2><ul>");
    let mut empty = true;
    for item in items.iter().filter(|s| !project.is_empty() && text(s, "project") == project) {
        empty = false;
        let name = text(item, "name");
        let current = if sandbox == name { " aria-current=\"true\"" } else { "" };
        let url = |view| page_url([("project", project), ("sandbox", name), ("view", view)]);
        let count = pending_branches(item);
        let review = if count == 0 { "Review".into() } else { merge_badge(count) };
        let review_label = if count == 0 {
            format!("Review {}", text(item, "label"))
        } else {
            format!("Review {} · {count} to merge", text(item, "label"))
        };
        let _ = write!(
            nav,
            "<li><a href=\"{}\"{current}><strong>{}</strong><small>{} {}</small></a>\
             <a class=\"review\" href=\"{}\" aria-label=\"{}\">{review}</a>{}</li>",
            html(&url("")),
            html(text(item, "label")),
            html(text(item, "agent")),
            state_label(item),
            html(&review_url(item)),
            html(&review_label),
            item_menu(item, true)
        );
    }
    if empty {
        nav.push_str(if project.is_empty() {
            "<li class=\"hint\">Select a project to see its sandboxes.</li>"
        } else {
            "<li class=\"hint\">No sandboxes yet.</li>"
        });
    }
    nav.push_str("</ul></nav></aside>");
    nav
}

fn removal_confirmation(project: &str, sandbox: Option<&Value>, items: &[Value]) -> String {
    let affected = items.iter()
        .filter(|item| text(item, "project") == project)
        .filter(|item| sandbox.is_none_or(|target| text(item, "name") == text(target, "name")))
        .filter(|item| list(&item["branches"]).iter().any(|b| b["ahead"].as_u64().unwrap_or(0) > 0))
        .map(|item| link(&review_url(item), text(item, "label")))
        .collect::<Vec<_>>();
    let alert = if affected.is_empty() {
        String::new()
    } else {
        format!(r#"<p role="alert">Review unmerged changes before deleting. Affected sandboxes include {}.</p>"#, affected.join(", "))
    };
    let mut args = vec![("project", project)];
    let (title, action, warning) = match sandbox {
        Some(item) => {
            let name = text(item, "name");
            args.push(("sandbox", name));
            (
                "Delete sandbox",
                "remove-sandbox",
                format!("Delete <strong>{}</strong> (<code>{}</code>) and its local changes?",
                    html(text(item, "label")), html(name)),
            )
        }
        None => (
            "Remove project and sandboxes",
            "remove-project",
            "Removing this project deletes its sandboxes and queued issues.".into(),
        ),
    };
    format!(
        "<h1>{title}</h1><code>{}</code><p>{warning}</p>{alert}{}{}",
        html(project),
        form(action, &args, "", title),
        link(&page_url(args), "Cancel")
    )
}

fn project_index(projects: &[Value]) -> String {
    let mut out = String::from("<h1>Projects</h1>");
    if projects.is_empty() {
        out.push_str(&format!(
            "<p class=\"lead\">Add a Git repository to run coding agents on it in disposable sandboxes. \
             Their work comes back as branches you review and merge.</p>\
             <section class=\"panel\"><h2>Add a project</h2>{}<p>{}</p></section>",
            form_as("primary", "add-project", &[],
                "<label>Repository path <input name=\"path\" placeholder=\"/home/you/src/project\" required></label>",
                "Add project"),
            link("/?view=repositories", "Or find repositories on this computer")
        ));
        return out;
    } else {
        out.push_str("<div class=\"repositories\">");
        for project in projects {
            let path = text(project, "path");
            let _ = write!(
                out,
                r#"<section class="panel"><a href="{}"><strong>{}</strong><code>{}</code></a>"#,
                html(&page_url([("project", path)])),
                html(text(project, "name")),
                html(path)
            );
            if project["missing"] != true {
                let _ = write!(
                    out,
                    r#"<div class="actions">{}{}</div>"#,
                    form_as("primary", "launch", &[("project", path), ("agent", "codex")], "", "Launch Codex"),
                    link(&page_url([("project", path), ("view", "issue")]), "Add issue")
                );
            }
            out.push_str("</section>");
        }
        out.push_str("</div>");
    }
    out.push_str(&format!("<p>{}</p>", link("/?view=repositories", "Find repositories")));
    out
}

fn hidden(name: &str, value: &str) -> String {
    format!(
        "<input type=\"hidden\" name=\"{name}\" value=\"{}\">",
        html(value)
    )
}

fn select<'a>(
    name: &str,
    options: impl IntoIterator<Item = (&'a str, &'a str)>,
    selected: &str,
) -> String {
    let mut out = format!("<select name=\"{name}\">");
    for (value, label) in options {
        let marker = if value == selected { " selected" } else { "" };
        let _ = write!(
            out,
            "<option value=\"{}\"{marker}>{}</option>",
            html(value),
            html(label)
        );
    }
    out.push_str("</select>");
    out
}

fn form(action: &str, args: &[(&str, &str)], controls: &str, button: &str) -> String {
    form_as("", action, args, controls, button)
}

/// A form whose button is the main call to action when `class` is "primary".
fn form_as(class: &str, action: &str, args: &[(&str, &str)], controls: &str, button: &str) -> String {
    let fields = args
        .iter()
        .map(|(key, value)| hidden(key, value))
        .collect::<String>();
    format!(
        "<form class=\"{class}\" method=\"post\" action=\"/actions\">{}{fields}{controls}<button>{}</button></form>",
        hidden("action", action),
        html(button)
    )
}

fn patch_html(patch: &str) -> String {
    let mut out = String::new();
    for line in patch.split_inclusive('\n') {
        let class = if line.starts_with("@@") || line.starts_with("diff --git ") {
            "hunk"
        } else if line.starts_with('+') {
            "added"
        } else if line.starts_with('-') {
            "removed"
        } else {
            out.push_str(&html(line));
            continue;
        };
        let _ = write!(out, "<span class=\"{class}\">{}</span>", html(line));
    }
    out
}

fn confirm(label: &str, form: &str) -> String {
    format!(
        "<details><summary>{}</summary>{form}</details>",
        html(label)
    )
}

fn page(status: u16, title: &str, nav: &str, content: &str) -> Response<Body> {
    let title = html(title);
    let out = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
        <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
        <title>{title} · gbx</title><link rel=\"stylesheet\" href=\"/style.css\"></head>\
        <body><a class=\"skip\" href=\"#main\">Skip to content</a><header><a class=\"brand\" href=\"/\">gbx</a><nav aria-label=\"Global\">\
        <a href=\"/?view=settings\">Settings</a></nav></header>\
        <div class=\"layout\">{nav}<main id=\"main\" tabindex=\"-1\">{content}</main></div></body></html>"
    );
    builder(status)
        .header("Content-Type", "text/html; charset=utf-8")
        .body(full(out))
        .unwrap()
}

fn redirect(location: &str) -> Response<Body> {
    builder(303)
        .header("Location", location)
        .body(full(Bytes::new()))
        .unwrap()
}

impl Daemon {
    async fn web_api(&self, method: Method, path: &str, q: Fields, body: Value) -> Result<Value> {
        let (status, data) = self.web_response(method, path, q, body).await?;
        if status.is_success() {
            Ok(data)
        } else {
            Err(fail(
                status.as_u16(),
                data["error"]
                    .as_str()
                    .or(data["message"].as_str())
                    .unwrap_or_else(|| status.canonical_reason().unwrap_or("Request failed")),
            ))
        }
    }

    async fn web_response(
        &self,
        method: Method,
        path: &str,
        q: Fields,
        body: Value,
    ) -> Result<(hyper::StatusCode, Value)> {
        let response = self.dispatch(method, path, q, body, false).await?;
        let status = response.status();
        let data = response.into_body().collect().await.unwrap().to_bytes();
        let data = serde_json::from_slice(&data).map_err(|e| fail(500, e.to_string()))?;
        Ok((status, data))
    }

    async fn web_get(&self, path: &str, q: &[(&str, &str)]) -> Result<Value> {
        self.web_api(
            Method::GET,
            path,
            q.iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            Value::Null,
        )
        .await
    }

    pub(super) async fn web_action(&self, req: Request<Incoming>) -> Result<Response<Body>> {
        let data = Self::read_body(req).await?;
        let values: Fields = url::form_urlencoded::parse(&data).into_owned().collect();
        let get = |key| field(&values, key);
        let (project, name, view) = (get("project"), get("sandbox"), get("view"));
        let back = page_url([
            ("project", project),
            ("sandbox", name),
            ("view", view),
            ("branch", get("branch")),
        ]);
        let result = self.apply_form(&values, &back).await;
        Ok(result.unwrap_or_else(|err| {
            page(
                err.status,
                "Request failed",
                "",
                &format!(
                    "<h1>Request failed</h1><p role=\"alert\">{}</p>{}",
                    html(&err.message),
                    link(&back, "Back")
                ),
            )
        }))
    }

    async fn apply_form(&self, values: &Fields, back: &str) -> Result<Response<Body>> {
        let get = |key| field(values, key);
        let (action, project, name) = (get("action"), get("project"), get("sandbox"));
        let sandbox = format!("sandboxes/{}", segment(name));
        let session = format!("sessions/{}", segment(get("session")));
        let issue = format!("backlog/{}", segment(get("issue")));
        let mut method = Method::POST;
        let mut location = back.to_owned();
        let (path, body) = match action {
            "add-project" => ("projects".into(), json!({"path": get("path")})),
            "remove-project" => {
                location = "/".into();
                (
                    "projects/remove".into(),
                    json!({"path": project, "deleteSandboxes": true}),
                )
            }
            "pause" | "resume" => {
                let mut settings = project_settings(&self.state, project);
                settings["path"] = json!(project);
                settings["paused"] = json!(action == "pause");
                ("projects/settings".into(), settings)
            }
            "project-settings" => (
                "projects/settings".into(),
                json!({
                    "path": project, "delivery": get("delivery"), "agent": get("agent"),
                    "parallel": get("parallel"), "paused": get("paused") == "yes"
                }),
            ),
            "environment" => (
                "projects/environment".into(),
                json!({"path": project, "environment": get("environment")}),
            ),
            "launch" => (
                "sandboxes".into(),
                json!({
                    "project": project, "agent": get("agent"), "name": get("name"), "defaultBase": true,
                    "baseBranch": Some(get("base")).filter(|s| !s.is_empty()),
                    "network": get("offline") != "yes"
                }),
            ),
            "rename" => (format!("{sandbox}/rename"), json!({"label": get("label")})),
            "remove-sandbox" => {
                method = Method::DELETE;
                location = page_url([("project", project)]);
                (sandbox, json!({}))
            }
            "start" | "stop" | "push" => (format!("{sandbox}/{action}"), json!({})),
            "new-session" => (
                format!("{sandbox}/sessions"),
                json!({
                    "command": if get("shell") == "yes" { json!(["bash", "-l"]) } else { Value::Null },
                    "cols": 120, "rows": 32
                }),
            ),
            "kill" => (format!("{session}/kill"), json!({})),
            "open-terminal" => {
                let id = get("session");
                let (name, _, _) = self.session_entry(id)?;
                let title = if name == LOGIN_NAME {
                    "gbx · Sign in".to_string()
                } else if let Ok(meta) = self.sandboxes.load(&name) {
                    let label = meta.label.as_deref().unwrap_or(&name);
                    match meta.project.as_deref() {
                        Some(project) => format!("gbx · {} · {label}", basename(project)),
                        None => format!("gbx · {label}"),
                    }
                } else {
                    format!("gbx · {name}")
                };
                let mut child = std::process::Command::new(config::TOOLS.terminal)
                    .args([
                        "-T",
                        &title,
                        "-o",
                        "window.dynamic_title=false",
                        "-o",
                        r#"terminal.osc52="Disabled""#,
                        "-e",
                    ])
                    .arg(std::env::current_exe()?)
                    .args(["terminal", id])
                    .env("GBX_HOME", self.state.canonicalize()?)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .map_err(|e| fail(503, format!("Could not open the terminal: {e}")))?;
                std::thread::spawn(move || child.wait());
                return Ok(redirect(back));
            }
            "login" => {
                let cols =
                    config::login(get("service"))
                        .map_or(200, |login| if login.wide { 500 } else { 200 });
                (
                    "login".into(),
                    json!({"service": get("service"), "cols": cols, "rows": 24}),
                )
            }
            "add-issue" | "edit-issue" => (
                if action == "add-issue" {
                    "backlog".into()
                } else {
                    issue
                },
                json!({"project": project, "text": get("text"), "agent": get("agent"), "delivery": get("delivery")}),
            ),
            "delete-issue" => {
                method = Method::DELETE;
                (issue, json!({}))
            }
            "merge" | "delete-branch" => {
                location = page_url([("project", project), ("sandbox", name), ("view", "review")]);
                (
                    format!("{sandbox}/{action}"),
                    json!({"branch": get("branch")}),
                )
            }
            "accept" => {
                let (status, result) = self
                    .web_response(
                        Method::POST,
                        &format!("{sandbox}/accept"),
                        Fields::new(),
                        json!({"force": get("force") == "yes"}),
                    )
                    .await?;
                if status.is_success() {
                    return Ok(redirect(back));
                }
                let message = text(&result, "message");
                if list(&result["host"]).is_empty() {
                    return Err(fail(status.as_u16(), message));
                }
                let args = [
                    ("project", project),
                    ("sandbox", name),
                    ("view", "review"),
                    ("force", "yes"),
                ];
                return Ok(page(
                    409,
                    "Confirm merge",
                    "",
                    &format!(
                        "<h1>Confirm merge</h1><p>{}</p>{} {}",
                        html(message),
                        form("accept", &args, "", "Accept and merge"),
                        link(back, "Back")
                    ),
                ));
            }
            "send-back" => (format!("{sandbox}/send-back"), json!({"text": get("text")})),
            "save-secret" => (
                "secrets".into(),
                json!({"service": get("service"), "value": get("value")}),
            ),
            "remove-secret" => ("secrets/remove".into(), json!({"service": get("service")})),
            "policy-default" => ("policy/default".into(), json!({"preset": get("preset")})),
            "policy-reset" => ("policy/reset".into(), json!({})),
            "remove-rule" => ("policy/remove-rule".into(), json!({"id": get("id")})),
            "add-rule" => (
                "policy/rules".into(),
                json!({
                    "action": get("decision"), "sandbox": get("scope"),
                    "resources": get("resource").split(',').map(str::trim).filter(|r| !r.is_empty()).collect::<Vec<_>>()
                }),
            ),
            _ => return Err(fail(404, "Unknown action")),
        };
        let result = self.web_api(method, &path, Fields::new(), body).await?;
        match action {
            "add-project" => location = page_url([("project", text(&result, "path"))]),
            "launch" => {
                let name = text(&result, "name");
                location = page_url([("project", project), ("sandbox", name)]);
                let result = self
                    .web_api(
                        Method::POST,
                        &format!("sandboxes/{}/sessions", segment(name)),
                        Fields::new(),
                        json!({"cols": 120, "rows": 32}),
                    )
                    .await;
                if let Err(error) = result {
                    return Ok(page(
                        error.status,
                        "Could not start the session",
                        "",
                        &format!(
                            "<h1>Could not start the session</h1><p role=\"alert\">{}</p>{}",
                            html(&error.message),
                            link(&location, "View sandbox")
                        ),
                    ));
                }
            }
            "login" => {
                location = page_url([("view", "settings"), ("session", text(&result, "id"))])
            }
            _ => {}
        }
        Ok(redirect(&location))
    }

    pub(super) async fn web_page(&self, q: Fields) -> Result<Response<Body>> {
        let (project, sandbox, view) = (
            field(&q, "project"),
            field(&q, "sandbox"),
            field(&q, "view"),
        );
        let projects = self.projects();

        // Bound concurrent Git queries and preserve the sandbox list order.
        let items: Vec<Value> = stream::iter(self.sandboxes.names())
            .map(|name| async move {
                if name == sandbox {
                    self.summary(&name).await
                } else {
                    self.sandboxes.summary(&name).await
                }
            })
            .buffered(4)
            .filter_map(|result| async move { result.ok() })
            .collect()
            .await;
        let selected = items.iter().find(|item| text(item, "name") == sandbox);
        let project = selected.map_or(project, |item| text(item, "project"));
        let nav = navigation(&projects, &items, project, sandbox);
        let (title, content): (String, String) = match view {
            "remove-sandbox" if selected.is_some() => (
                "Delete sandbox".into(),
                removal_confirmation(project, selected, &items),
            ),
            "remove-project" if sandbox.is_empty() && projects.iter().any(|p| text(p, "path") == project) => (
                "Remove project".into(),
                removal_confirmation(project, None, &items),
            ),
            "settings" => ("Settings".into(), self.settings(field(&q, "session")).await?),
            "repositories" => ("Find repositories".into(), self.repositories(field(&q, "scope")).await?),
            _ if !sandbox.is_empty() => {
                self.sandbox(sandbox)?;
                let item = match selected {
                    Some(item) => item.clone(),
                    None => self.summary(sandbox).await?,
                };
                (text(&item, "label").into(), self.sandbox_page(&item, view, field(&q, "branch")).await?)
            }
            _ => match projects.iter().find(|p| text(p, "path") == project) {
                Some(item) => (text(item, "name").into(), self.project_page(item, view).await?),
                None => ("Projects".into(), project_index(&projects)),
            },
        };
        Ok(page(200, &title, &nav, &content))
    }

    async fn repositories(&self, scope: &str) -> Result<String> {
        let entries = self.web_get("repositories", &[("scope", scope)]).await?;
        let mut out = format!(
            "<h1>Find repositories</h1><nav>{} {}</nav>",
            link("/?view=repositories", "Home directory"),
            link("/?view=repositories&scope=outside", "Other directories")
        );
        for item in list(&entries) {
            let path = text(item, "path");
            let _ = write!(
                out,
                "<div class=\"row\"><div><strong>{}</strong><br><code>{}</code></div>{}</div>",
                html(text(item, "name")),
                html(path),
                form("add-project", &[("path", path)], "", "Add")
            );
        }
        if list(&entries).is_empty() {
            out.push_str("<p>No repositories found.</p>");
        }
        Ok(out)
    }

    async fn project_page(&self, item: &Value, view: &str) -> Result<String> {
        let project = text(item, "path");
        let project_args = [("project", project)];
        let settings_args = [("project", project), ("view", "project-settings")];
        let mut out = format!(
            "<h1>{}</h1><p><code>{}</code></p><nav>{} {} {}</nav>",
            html(text(item, "name")),
            html(project),
            tab(&page_url(project_args), "Work", view != "project-settings"),
            tab(&page_url(settings_args), "Settings", view == "project-settings"),
            link(&page_url([("project", project), ("view", view)]), "Refresh")
        );
        let (action, label) = if item["paused"] == true {
            ("resume", "Resume queue")
        } else {
            ("pause", "Pause queue")
        };
        let queue_control = form(action, &project_args, "", label);
        if view == "queue" {
            out.push_str("<p>Pausing prevents new issues from starting. Running agents continue.</p>");
            out.push_str(&queue_control);
            return Ok(out);
        }
        let agent = agent_options(text(item, "agent"), true);
        let delivery = delivery_options(text(item, "delivery"));
        if view == "project-settings" {
            let options = [
                ("automatic", "Automatic"),
                ("none", "Standard packages"),
                ("manifest.scm", "manifest.scm"),
                ("guix.scm", "guix.scm"),
            ];
            let environment = text(item, "environment");
            let options = options.into_iter().filter(|(name, _)| {
                matches!(*name, "automatic" | "none")
                    || *name == environment
                    || list(&item["manifests"]).iter().any(|m| m == name)
            });
            let paused = if item["paused"] == true {
                " checked"
            } else {
                ""
            };
            let _ = write!(out, "<h2>Environment</h2>{}<h2>Issue defaults</h2>{}{}",
                form("environment", &settings_args,
                    &format!("<label>Packages {}</label>", select("environment", options, environment)), "Save environment"),
                form("project-settings", &settings_args, &format!(
                    "<label>Agent {agent}</label><label>Review {delivery}</label>\
                     <label>Agents at a time <input name=\"parallel\" type=\"number\" min=\"1\" max=\"8\" required value=\"{}\"></label>\
                     <label><input type=\"checkbox\" name=\"paused\" value=\"yes\"{paused}> Pause queue</label>", item["parallel"]), "Save issue defaults"),
                link(&page_url([("project", project), ("view", "remove-project")]), "Remove project"));
            return Ok(out);
        }
        if item["missing"] == true {
            out.push_str("<p>Repository directory is missing.</p>");
        } else {
            let branches = self
                .web_get("projects/branches", &[("path", project)])
                .await?;
            let base = select(
                "base",
                std::iter::once(("", "Automatic")).chain(
                    list(&branches["branches"])
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|name| (name, name)),
                ),
                "",
            );
            let focus = |on: bool| if on { " autofocus" } else { "" };
            let _ = write!(out, "<div class=\"cards\">\
                <section class=\"panel\"><h2>Run an agent</h2><p>Start a sandbox and open an agent terminal in it.</p>{}</section>\
                <section class=\"panel\"><h2>Queue an issue</h2><p>Describe the work. An agent picks it up and delivers a result.</p>{}</section></div>",
                form_as("primary", "launch", &project_args, &format!(
                    "<details class=\"more\"{}><summary>Options</summary><label>Agent {}</label><label>Base branch {base}</label>\
                    <label>Sandbox name <input{} name=\"name\" placeholder=\"Automatic\"></label>\
                    <label><input type=\"checkbox\" name=\"offline\" value=\"yes\"> Offline</label></details>",
                    if view == "launch" { " open" } else { "" }, agent_options("codex", false),
                    focus(view == "launch")), "Launch"),
                form_as("primary", "add-issue", &project_args, &format!(
                    "<label>Description <textarea{} name=\"text\" maxlength=\"20000\" rows=\"3\" required></textarea></label>\
                    <details class=\"more\"><summary>Options</summary><label>Agent {agent}</label><label>Review {delivery}</label></details>",
                    focus(view == "issue")), "Queue issue"));
        }
        let mut backlog = self.backlog.list();
        backlog.retain(|issue| text(issue, "project") == project);
        let _ = write!(
            out,
            r#"<div class="actions"><h2>Queue <span class="count">{}</span>{}</h2>{queue_control}</div>"#,
            backlog.len(),
            if item["paused"] == true { " (paused)" } else { "" }
        );
        if backlog.is_empty() {
            out.push_str("<p class=\"empty\">No issues queued.</p>");
        }
        for issue in &backlog {
            let args = [("project", project), ("issue", text(issue, "id"))];
            let _ = write!(out, "<details class=\"panel\"><summary>{}</summary><p>{}</p>{}{}</details>",
                html(text(issue, "text").lines().next().unwrap_or("Issue")), html(text(issue, "blocked")),
                form("edit-issue", &args, &format!("<label>Description <textarea name=\"text\" maxlength=\"20000\" required>{}</textarea></label>\
                    <label>Agent {}</label><label>Review {}</label>", html(text(issue, "text")),
                    agent_options(text(issue, "agent"), true), delivery_options(text(issue, "delivery"))), "Save issue"),
                confirm("Delete issue", &form("delete-issue", &args, "", "Delete issue")));
        }
        Ok(out)
    }

    async fn sandbox_page(&self, item: &Value, view: &str, branch: &str) -> Result<String> {
        let project = text(item, "project");
        let name = text(item, "name");
        let args = [("project", project), ("sandbox", name), ("view", view)];
        let url = |view| page_url([("project", project), ("sandbox", name), ("view", view)]);
        let mut out = format!(
            "<h1>{}</h1><p>{} {}</p><nav>{} {} {} {} {} {}</nav>",
            html(text(item, "label")),
            html(text(item, "agent")),
            state_label(item),
            link(&page_url([("project", project)]), "← Project"),
            tab(&url(""), "Terminal", view == ""),
            tab(&url("review"), "Review", view == "review"),
            tab(&url("network"), "Network", view == "network"),
            tab(&url("activity"), "Activity", view == "activity"),
            link(&page_url([("project", project), ("sandbox", name), ("view", view), ("branch", branch)]), "Refresh")
        );
        if let Some(error) = item["error"].as_str() {
            let _ = write!(out, "<p role=\"alert\">{}</p>", html(error));
            if item["suggestStandardPackages"] == true {
                out.push_str("<p>Try the standard packages in Project settings before launching a replacement sandbox.</p>");
            }
        }
        let action_args = [("project", project), ("sandbox", name)];
        let rename = || form(
            "rename", &action_args,
            &format!(r#"<label>Name <input name="label" value="{}" required></label>"#, html(text(item, "label"))),
            "Rename",
        );
        let power = || if item["status"] == "running" {
            form("stop", &action_args, "", "Stop sandbox")
        } else {
            form("start", &action_args, "", "Start sandbox")
        };
        let publish = || form("push", &action_args, "", "Publish branches");
        match view {
            "rename" => out.push_str(&rename()),
            "power" => out.push_str(&power()),
            "push" => out.push_str(&publish()),
            "network" => {
                let entries = self.network(Some(name), 200);
                out.push_str("<h2>Network connections</h2>");
                if entries.is_empty() {
                    out.push_str("<p class=\"empty\">No network connections recorded.</p>");
                }
                for entry in &entries {
                    let host = text(entry, "host");
                    let port = entry["port"].as_u64().unwrap_or(443);
                    let resource = if matches!(port, 80 | 443) {
                        host.to_owned()
                    } else {
                        format!("{host}:{port}")
                    };
                    let _ = write!(
                        out,
                        "<div class=\"row\"><div><strong>{}</strong> · {}<br>{}</div>",
                        html(&resource),
                        html(text(entry, "decision")),
                        html(text(entry, "rule"))
                    );
                    if entry["decision"] == "deny"
                        && text(entry, "rule").contains("not allowed by policy")
                    {
                        let allow = [
                            ("project", project),
                            ("sandbox", name),
                            ("view", view),
                            ("decision", "allow"),
                            ("resource", resource.as_str()),
                        ];
                        let local = [allow.as_slice(), &[("scope", name)]].concat();
                        let _ = write!(
                            out,
                            "{} {}",
                            confirm(
                                "Allow here",
                                &form("add-rule", &local, "", "Allow for this sandbox")
                            ),
                            confirm(
                                "Allow everywhere",
                                &form("add-rule", &allow, "", "Allow for all sandboxes")
                            )
                        );
                    }
                    out.push_str("</div>");
                }
                if entries.is_empty() {
                    out.push_str("<p>No connections yet.</p>");
                }
            }
            "activity" => out.push_str(&activity(&self.audit_entries(Some(name), 100))),
            "review" => {
                let branches = list(&item["branches"]);
                if let Some(issue) = item["issue"].as_str() {
                    out.push_str("<h2>Issue</h2>");
                    let _ = write!(out, "<p class=\"preserve\">{}</p>", html(issue));
                    if let Some(url) = item["artifact"]["url"]
                        .as_str()
                        .filter(|url| url.starts_with("http://localhost:"))
                    {
                        let _ = write!(out, "<p>{}</p><iframe title=\"Result\" sandbox=\"allow-scripts allow-forms allow-modals\" src=\"{}\"></iframe>",
                            link(url, "Open result"), html(url));
                    }
                    if !matches!(text(item, "state"), "merged" | "merging") {
                        let _ = write!(out, "{}{}",
                            form_as("primary", "accept", &args, "", "Accept issue"),
                            form("send-back", &args, "<label>Feedback <textarea name=\"text\" maxlength=\"20000\" rows=\"2\" required></textarea></label>", "Send back"));
                    }
                }
                out.push_str("<h2>Published branches</h2>");
                if branches.is_empty() {
                    out.push_str("<p class=\"empty\">No published branches yet. Publish your sandbox branches to review them here.</p>");
                    out.push_str(&form_as("primary", "push", &args, "", "Publish branches"));
                } else {
                    out.push_str("<p>Choose a branch to read its changes, then merge it into the project.</p>");
                }
                for b in branches {
                    let name = text(b, "branch");
                    let ahead = b["ahead"].as_u64().unwrap_or(0);
                    let label = match ahead {
                        0 => name.to_owned(),
                        1 => format!("{name} · 1 commit ahead"),
                        n => format!("{name} · {n} commits ahead"),
                    };
                    let _ = write!(
                        out,
                        "<div class=\"branch\">{}</div>",
                        tab(
                            &page_url([
                                ("project", project),
                                ("sandbox", text(item, "name")),
                                ("view", "review"),
                                ("branch", name)
                            ]),
                            &label,
                            branch == name
                        )
                    );
                }
                if !branch.is_empty() && branches.iter().any(|b| text(b, "branch") == branch) {
                    let diff = self
                        .web_get(
                            &format!("sandboxes/{}/diff", segment(name)),
                            &[("branch", branch)],
                        )
                        .await?;
                    let branch_args = [args.as_slice(), &[("branch", branch)]].concat();
                    let _ = write!(out, "<h3>Commits on <code>{}</code></h3><ul>", html(branch));
                    for commit in list(&diff["commits"]) {
                        let _ = write!(
                            out,
                            "<li><code>{}</code> {}</li>",
                            html(text(commit, "sha").get(..8).unwrap_or("")),
                            html(text(commit, "subject"))
                        );
                    }
                    out.push_str("</ul><h3>Changed files</h3><ul>");
                    for file in list(&diff["files"]) {
                        let notice = if file["runsOnHost"] == true {
                            " · Runs on the host"
                        } else {
                            ""
                        };
                        let _ = write!(
                            out,
                            "<li><code>{}</code>{notice}</li>",
                            html(text(file, "file"))
                        );
                    }
                    let _ = write!(
                        out,
                        "</ul><div class=\"branch-actions\">{}{}</div><pre class=\"patch\"><code>{}</code></pre>",
                        form_as("primary", "merge", &branch_args, "", "Merge into project"),
                        confirm(
                            "Delete branch",
                            &form("delete-branch", &branch_args, "", "Delete published branch")
                        ),
                        patch_html(text(&diff, "patch"))
                    );
                    if diff["truncated"] == true {
                        out.push_str("<p>The diff is truncated. View the full diff with Git.</p>");
                    }
                }
            }
            _ => {
                let sessions = list(&item["sessions"]);
                if sessions.is_empty() {
                    out.push_str("<p class=\"empty\">No terminals yet. Start the agent, or a plain shell, to work in this sandbox.</p>");
                }
                for session in sessions {
                    out.push_str(&terminal_controls(session, &args));
                }
                let shell = [args.as_slice(), &[("shell", "yes")]].concat();
                let _ = write!(
                    out,
                    "<div class=\"actions\">{}{}</div>",
                    form_as(if sessions.is_empty() { "primary" } else { "" }, "new-session", &args, "", "Start agent"),
                    form("new-session", &shell, "", "Start shell")
                );
                let _ = write!(
                    out,
                    "<details class=\"panel controls\"><summary>More</summary>{}<div class=\"actions\">{}{}{}</div></details>",
                    rename(),
                    publish(),
                    power(),
                    link(&url("remove-sandbox"), "Delete sandbox")
                );
            }
        }
        Ok(out)
    }

    async fn settings(&self, session: &str) -> Result<String> {
        let args = [("view", "settings")];
        let mut out = String::from("<h1>Settings</h1><h2>Credentials</h2>");
        let active = self
            .sandboxes
            .peek_rt(LOGIN_NAME, |runtime| {
                runtime
                    .sessions
                    .last()
                    .filter(|session| session.code().is_none())
                    .cloned()
            })
            .flatten();
        let launch = self
            .session_entry(session)
            .ok()
            .filter(|(name, _, _)| name == LOGIN_NAME)
            .map(|(_, session, _)| session);
        if let Some(session) = launch.or(active) {
            out.push_str(&terminal_controls(&session.summary(), &args));
        }
        for login in LOGINS {
            let fields = [("view", "settings"), ("service", login.service)];
            let _ = write!(
                out,
                "<div class=\"row\"><div><strong>{}</strong><br>{}</div>{}</div>",
                html(login.label),
                html(login.hint.unwrap_or("")),
                form("login", &fields, "", "Sign in")
            );
        }
        let secrets = self.web_get("secrets", &[]).await?;
        for service in list(&secrets) {
            let id = text(service, "service");
            let fields = [("view", "settings"), ("service", id)];
            let _ = write!(
                out,
                "<details class=\"panel\"><summary>{} · {}</summary>",
                html(id),
                if service["set"] == true {
                    "Configured"
                } else {
                    "Unset"
                }
            );
            if service["structured"] != true {
                out.push_str(&form("save-secret", &fields,
                    "<label>Secret <input name=\"value\" type=\"password\" autocomplete=\"off\" required></label>", "Save secret"));
            }
            if service["set"] == true {
                out.push_str(&confirm(
                    "Remove credentials",
                    &form("remove-secret", &fields, "", "Remove credentials"),
                ));
            }
            out.push_str("</details>");
        }
        let policy = self.web_get("policy", &[]).await?;
        let _ = write!(out, "<h2>Network policy</h2>{}{}{}",
            form("policy-default", &args, &format!("<label>Default policy {}</label>",
                select("preset", PRESET_NAMES.iter().map(|name| (*name, *name)), text(&policy, "default"))), "Save policy"),
            form("add-rule", &args, "<label>Decision <select name=\"decision\"><option>allow</option><option>deny</option></select></label>\
                <label>Hosts <input name=\"resource\" placeholder=\"example.com\" required></label>\
                <label>Sandbox (optional) <input name=\"scope\"></label>", "Add network rule"),
            confirm("Reset policy", &form("policy-reset", &args, "", "Reset policy")));
        for rule in list(&policy["rules"]) {
            let fields = [("view", "settings"), ("id", text(rule, "id"))];
            let _ = write!(
                out,
                "<div class=\"row\"><code>{}</code>{}</div>",
                html(&rule.to_string()),
                form("remove-rule", &fields, "", "Remove rule")
            );
        }
        out.push_str(&activity(&self.audit_entries(None, 100)));
        Ok(out)
    }
}

fn agent_options(selected: &str, issues_only: bool) -> String {
    select(
        "agent",
        AGENTS
            .iter()
            .filter(|a| !issues_only || a.issue.is_some())
            .map(|a| (a.name, a.name)),
        selected,
    )
}

fn delivery_options(selected: &str) -> String {
    select(
        "delivery",
        [
            ("merge", "Merge automatically"),
            ("artifact", "Review result"),
            ("code", "Review code"),
        ],
        selected,
    )
}

fn terminal_controls(session: &Value, args: &[(&str, &str)]) -> String {
    let id = text(session, "id");
    let fields = [args, &[("session", id)]].concat();
    let label = html(text(session, "label"));
    if session["running"] != true {
        return format!(
            "<div class=\"row\"><strong>{label}</strong> Exited ({})</div>",
            session["code"]
        );
    }
    format!("<div class=\"row session\"><div><strong>{label}</strong><br><code>gbx terminal {}</code></div>{}{}</div>",
        html(id), form_as("primary", "open-terminal", &fields, "", "Open terminal"),
        confirm("End session", &form("kill", &fields, "", "End session")))
}

fn activity(entries: &[Value]) -> String {
    if entries.is_empty() {
        return "<h2>Activity</h2><p class=\"empty\">No activity recorded.</p>".into();
    }
    let mut out = String::from("<h2>Activity</h2><table><thead><tr><th>Time</th><th>Event</th><th>Details</th></tr></thead><tbody>");
    for entry in entries.iter().rev() {
        let mut details = entry.clone();
        if let Some(details) = details.as_object_mut() {
            details.shift_remove("time");
            details.shift_remove("event");
        }
        let _ = write!(
            out,
            "<tr><td>{}</td><td>{}</td><td><code>{}</code></td></tr>",
            html(text(entry, "time")),
            html(text(entry, "event")),
            html(&details.to_string())
        );
    }
    out.push_str("</tbody></table>");
    out
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn patch_preserves_whitespace_and_escapes_markup() {
        assert_eq!(
            patch_html(" context\n+<a>\n-&"),
            " context\n<span class=\"added\">+&lt;a&gt;\n</span><span class=\"removed\">-&amp;</span>"
        );
    }

    #[test]
    fn counts_branches_with_new_commits_and_skips_issue_checkpoints() {
        let mut item = json!({"branches": [
            {"branch": "main", "ahead": 3},
            {"branch": "merged", "ahead": 0},
            {"branch": "wip", "ahead": 1}
        ]});
        assert_eq!(pending_branches(&item), 2);
        item["issue"] = json!("Fix it");
        assert_eq!(pending_branches(&item), 1);
    }

    #[test]
    fn review_shortcut_only_selects_a_unique_pending_branch() {
        let mut item = json!({"project": "p", "name": "s", "branches": [
            {"branch": "feature/ui", "ahead": 2},
            {"branch": "main", "ahead": 0}
        ]});
        assert_eq!(review_url(&item), "/?project=p&sandbox=s&view=review&branch=feature%2Fui");
        item["branches"][1]["ahead"] = json!(1);
        assert_eq!(review_url(&item), "/?project=p&sandbox=s&view=review");
    }

    #[test]
    fn removal_requires_a_post_for_the_displayed_target() {
        let item = json!({"project": "/a&b", "name": "box", "label": "<test>",
            "branches": [{"branch": "feature", "ahead": 2}]});
        let items = std::slice::from_ref(&item);
        let sandbox = removal_confirmation("/a&b", Some(&item), items);
        assert!(sandbox.contains("&lt;test&gt;"));
        assert!(sandbox.contains(&form("remove-sandbox", &[("project", "/a&b"), ("sandbox", "box")], "", "Delete sandbox")));
        assert!(!sandbox.contains("remove-project"));
        let project = removal_confirmation("/a&b", None, items);
        assert!(project.contains("sandboxes and queued issues"));
        assert!(project.contains(&form("remove-project", &[("project", "/a&b")], "", "Remove project and sandboxes")));
        assert!(project.contains("Cancel"));
        assert!(project.contains("unmerged changes"));
        assert!(sandbox.contains("view=review&amp;branch=feature"));
        assert!(!removal_confirmation("/other", None, items).contains("unmerged changes"));
    }

    #[test]
    fn sidebar_actions_reflect_queue_and_container_state() {
        let mut project = json!({"path": "/p", "name": "P", "paused": true});
        assert!(item_menu(&project, false).contains("Resume queue"));
        project["paused"] = json!(false);
        assert!(item_menu(&project, false).contains("Pause queue"));

        let mut item = json!({"project": "/p", "name": "box", "status": "running"});
        assert!(item_menu(&item, true).contains("Stop sandbox"));
        item["status"] = json!("stopped");
        assert!(item_menu(&item, true).contains("Start sandbox"));
    }

    #[test]
    fn project_cards_offer_shortcuts_only_for_available_repositories() {
        let cards = project_index(&[
            json!({"path": "a", "name": "A"}),
            json!({"path": "b", "name": "B", "missing": true}),
        ]);
        assert_eq!(cards.matches("Launch Codex").count(), 1);
        assert!(cards.contains(&hidden("project", "a")));
        assert!(cards.contains(&hidden("agent", "codex")));
        assert!(cards.contains("project=a&amp;view=issue"));
        assert!(!cards.contains("project=b&amp;view=issue"));
    }

    #[test]
    fn project_badge_skips_selection_only_for_one_sandbox_with_work() {
        let projects = [json!({"path": "a", "name": "A"})];
        let items = ["one", "two"].map(|name| json!({
            "project": "a", "name": name, "branches": [{"branch": "fix", "ahead": 1}]
        }));
        let single = navigation(&projects, &items[..1], "", "");
        assert!(single.contains("sandbox=one&amp;view=review&amp;branch=fix"));
        let multiple = navigation(&projects, &items, "", "");
        assert!(!multiple.contains("sandbox=one"));
        assert!(multiple.contains("2 to merge"));
    }

    #[test]
    fn menus_scope_sandboxes_and_link_to_their_reviews() {
        let projects = [json!({"path": "a", "name": "A"}), json!({"path": "b", "name": "B"})];
        let items = [
            json!({"project": "a", "name": "one", "label": "<one>", "branches": [{"ahead": 2}]}),
            json!({"project": "b", "name": "two", "label": "Other", "branches": []}),
        ];
        let nav = navigation(&projects, &items, "a", "one");
        assert_eq!(nav.matches("aria-current=\"true\"").count(), 2);
        assert_eq!(nav.matches("class=\"pending\"").count(), 2);
        assert!(nav.contains("&lt;one&gt;"));
        assert!(!nav.contains("Other"));
        assert!(nav.contains("project=b&amp;view=issue"));
        assert!(nav.contains("sandbox=one&amp;view=rename"));
        assert!(nav.contains("Actions for &lt;one&gt;"));
        assert!(!nav.contains("sandbox=two"));
        assert!(nav.contains("project=a&amp;sandbox=one&amp;view=review"));
        let other = navigation(&projects, &items, "b", "");
        assert_eq!(other.matches("class=\"pending\"").count(), 1);
        assert!(other.contains("Other"));
    }
}
