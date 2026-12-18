// Each project's backlog: issues waiting for an agent.
// SPDX-License-Identifier: MIT
//
// Agents pick up the oldest issue of a project when fewer than the project's
// limit are working on its issues.  A picked-up issue leaves the backlog and
// becomes an issue sandbox, which carries it from there.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use serde_json::{json, Value};

use crate::config;
use crate::error::Result;
use crate::issues::normalize;
use crate::sandbox::{logged_in, Event, Sandboxes};
use crate::store::{load_backlog, load_project_settings, save_backlog};
use crate::util::{now_iso, uuid};

const TICK: Duration = Duration::from_secs(3);

fn takes_issues(agent: &str) -> bool {
    config::agent(agent).is_some_and(|a| a.issue.is_some())
}

/// The settings of PROJECT, with defaults.
pub fn project_settings(state: &Path, project: &str) -> Value {
    let all = load_project_settings(state);
    let s = all.get(project).cloned().unwrap_or(json!({}));
    let agent = s["agent"].as_str().filter(|a| takes_issues(a)).unwrap_or("claude");
    let parallel = s["parallel"].as_i64().filter(|p| *p >= 1 && s["parallel"].is_i64()).map(|p| p.min(8)).unwrap_or(1);
    json!({ "delivery": normalize(s["delivery"].as_str()), "agent": agent, "parallel": parallel,
            "paused": crate::util::truthy(&s["paused"]) })
}

pub type Start = Arc<dyn Fn(Value) -> Pin<Box<dyn Future<Output = Result<()>> + Send>> + Send + Sync>;
pub type Notify = Arc<dyn Fn() + Send + Sync>;

pub struct Backlog {
    sandboxes: Sandboxes,
    /// Creates the issue's sandbox and starts its agent.
    start: Start,
    notify: Notify,
    /// Why an issue can't start.
    blocked: Mutex<HashMap<String, String>>,
    starting: Mutex<HashSet<String>>,
    busy: AtomicBool,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl Backlog {
    pub fn new(sandboxes: Sandboxes, start: Start, notify: Notify) -> Arc<Self> {
        let backlog = Arc::new(Backlog {
            sandboxes: sandboxes.clone(), start, notify, blocked: Mutex::new(HashMap::new()),
            starting: Mutex::new(HashSet::new()), busy: AtomicBool::new(false), tasks: Mutex::new(Vec::new()),
        });
        let weak = Arc::downgrade(&backlog);
        let mut events = sandboxes.subscribe();
        let w = weak.clone();
        let listener = tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(Event::Change(_)) => match w.upgrade() { Some(b) => b.kick(), None => break },
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
            }
        });
        let ticker = tokio::spawn(async move {
            let mut interval = tokio::time::interval(TICK);
            loop {
                interval.tick().await;
                let Some(b) = Weak::upgrade(&weak) else { break };
                b.kick();
            }
        });
        backlog.tasks.lock().unwrap().extend([listener, ticker]);
        backlog
    }

    pub fn close(&self) {
        for t in self.tasks.lock().unwrap().drain(..) {
            t.abort();
        }
    }

    fn state(&self) -> &Path {
        &self.sandboxes.state
    }

    pub fn items(&self) -> Vec<Value> {
        load_backlog(self.state())
    }

    pub fn list(&self) -> Vec<Value> {
        let blocked = self.blocked.lock().unwrap();
        self.items().into_iter().map(|mut i| {
            let id = i["id"].as_str().unwrap_or("").to_string();
            i["blocked"] = json!(blocked.get(&id));
            i
        }).collect()
    }

    pub fn add(self: &Arc<Self>, project: &str, text: &str, delivery: Option<&str>, agent: Option<&str>) -> Result<Value> {
        let settings = project_settings(self.state(), project);
        let item = json!({
            "id": uuid(), "project": project, "text": text,
            "delivery": normalize(Some(delivery.filter(|d| !d.is_empty()).unwrap_or(settings["delivery"].as_str().unwrap()))),
            "agent": agent.filter(|a| takes_issues(a)).unwrap_or(settings["agent"].as_str().unwrap()),
            "created": now_iso(),
        });
        let mut items = self.items();
        items.push(item.clone());
        save_backlog(self.state(), &items)?;
        self.kick();
        Ok(item)
    }

    pub fn update(self: &Arc<Self>, id: &str, patch: &Value) -> Result<Option<Value>> {
        let mut items = self.items();
        let Some(item) = items.iter_mut().find(|i| i["id"] == id) else { return Ok(None) };
        if let Some(text) = patch["text"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
            item["text"] = json!(text);
        }
        if crate::util::truthy(&patch["delivery"]) {
            item["delivery"] = json!(normalize(patch["delivery"].as_str()));
        }
        if let Some(agent) = patch["agent"].as_str().filter(|a| takes_issues(a)) {
            item["agent"] = json!(agent);
        }
        let item = item.clone();
        save_backlog(self.state(), &items)?;
        self.blocked.lock().unwrap().remove(id);
        self.kick();
        Ok(Some(item))
    }

    pub fn remove(&self, id: &str) -> Result<bool> {
        let items = self.items();
        if !items.iter().any(|i| i["id"] == id) {
            return Ok(false);
        }
        save_backlog(self.state(), &items.into_iter().filter(|i| i["id"] != id).collect::<Vec<_>>())?;
        self.blocked.lock().unwrap().remove(id);
        Ok(true)
    }

    /// Start what the agents have room for.
    pub fn kick(self: &Arc<Self>) {
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let this = self.clone();
        tokio::spawn(async move {
            this.dispatch().await;
            this.busy.store(false, Ordering::SeqCst);
        });
    }

    async fn dispatch(&self) {
        let sb = &self.sandboxes;
        for item in self.items() {
            let id = item["id"].as_str().unwrap_or("").to_string();
            let project = item["project"].as_str().unwrap_or("").to_string();
            let agent = item["agent"].as_str().unwrap_or("").to_string();
            if self.blocked.lock().unwrap().contains_key(&id) || self.starting.lock().unwrap().contains(&id) {
                continue;
            }
            let settings = project_settings(self.state(), &project);
            if settings["paused"] == true {
                continue;
            }
            let items = self.items();
            let starting_here = self.starting.lock().unwrap().iter()
                .filter(|s| items.iter().any(|i| i["id"] == s.as_str() && i["project"] == project.as_str())).count();
            if (sb.working(&project) + starting_here) as i64 >= settings["parallel"].as_i64().unwrap_or(1) {
                continue;
            }
            if !logged_in(self.state(), &agent, &[]) {
                self.blocked.lock().unwrap().insert(id, format!("{agent} is not signed in; see Settings → Credentials."));
                (self.notify)();
                continue;
            }
            self.starting.lock().unwrap().insert(id.clone());
            match (self.start)(item.clone()).await {
                Ok(()) => {
                    let rest: Vec<Value> = self.items().into_iter().filter(|i| i["id"] != id.as_str()).collect();
                    let _ = save_backlog(self.state(), &rest);
                }
                Err(err) => {
                    self.blocked.lock().unwrap().insert(id.clone(), err.message);
                }
            }
            self.starting.lock().unwrap().remove(&id);
            (self.notify)();
        }
    }
}
