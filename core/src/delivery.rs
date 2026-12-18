// What happens to an issue's work when the agent is done.
// SPDX-License-Identifier: MIT
//
// With automatic delivery, gbx merges committed work when a push publishes
// it, then stops the sandbox.  Host-evaluated files and failed merges wait
// for review.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use crate::audit::audit;
use crate::error::Result;
use crate::gitremote;
use crate::sandbox::{Event, Meta, Sandboxes};
use crate::util::now_iso;

const TICK: Duration = Duration::from_secs(5);

async fn ready_branches(meta: &Meta) -> Vec<Value> {
    let Some(project) = meta.project.as_deref() else { return Vec::new() };
    let Some(tip) = gitremote::base_tip(project, meta.base_branch.as_deref()).await else { return Vec::new() };
    gitremote::branches(project, &meta.name, Some(&tip)).await.unwrap_or_default().into_iter()
        .filter(|b| b["ahead"].as_u64().unwrap_or(0) > 0 && b["branch"] != "wip")
        .collect()
}

pub struct Delivery {
    sandboxes: Sandboxes,
    /// Merges take turns in your worktree.
    queue: Arc<tokio::sync::Mutex<()>>,
    dirty: Arc<Mutex<BTreeSet<String>>>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Delivery {
    pub fn new(sandboxes: Sandboxes) -> Arc<Self> {
        // Pick up pushes after a restart.
        let dirty = Arc::new(Mutex::new(sandboxes.names().into_iter().collect::<BTreeSet<_>>()));
        let mut events = sandboxes.subscribe();
        let d2 = dirty.clone();
        let listener = tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(Event::Push(name)) => {
                        d2.lock().unwrap().insert(name);
                    }
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
            }
        });
        Arc::new_cyclic(|weak: &std::sync::Weak<Delivery>| {
            let weak = weak.clone();
            let ticker = tokio::spawn(async move {
                let mut interval = tokio::time::interval(TICK);
                interval.tick().await;
                loop {
                    interval.tick().await;
                    let Some(d) = weak.upgrade() else { break };
                    d.tick().await;
                }
            });
            Delivery { sandboxes, queue: Arc::new(tokio::sync::Mutex::new(())), dirty, tasks: vec![listener, ticker] }
        })
    }

    pub fn close(&self) {
        for t in &self.tasks {
            t.abort();
        }
    }

    /// The UI shows idle issues differently, so tell it when one becomes
    /// idle; and deliver what was pushed.
    pub async fn tick(&self) {
        let sb = &self.sandboxes;
        for name in sb.runtime_names() {
            if !sb.exists(&name) {
                continue;
            }
            let idle = sb.idle(&name);
            let changed = sb.with_rt(&name, |r| {
                let changed = r.was_idle != idle;
                r.was_idle = idle;
                changed
            });
            if changed && sb.load(&name).is_ok_and(|m| m.issue.is_some()) {
                sb.emit(Event::Change(name));
            }
        }
        let dirty: Vec<String> = std::mem::take(&mut *self.dirty.lock().unwrap()).into_iter().collect();
        for name in dirty {
            self.deliver(&name).await;
        }
    }

    /// Merge the published work of NAME.  Work that changes files that run
    /// on your machine waits, unless FORCE.  { ok, message, host }.
    pub async fn land(&self, name: &str, force: bool) -> Result<Value> {
        let _turn = self.queue.lock().await;
        self.merge(name, force, None).await
    }

    /// The Code tab merges one selected branch at a time.
    pub async fn land_branch(&self, name: &str, branch: &str) -> Result<Value> {
        let _turn = self.queue.lock().await;
        let meta = self.sandboxes.load(name)?;
        let project = meta.project.clone().unwrap_or_default();
        let result = gitremote::merge(&project, name, branch, meta.base_branch.as_deref(), None).await?;
        if result["ok"] == true {
            audit(&self.sandboxes.state, "merge", json!({ "sandbox": name, "branch": branch }));
            self.complete_if_merged(&meta).await?;
        }
        Ok(result)
    }

    async fn merge(&self, name: &str, force: bool, published: Option<Vec<Value>>) -> Result<Value> {
        let meta = self.sandboxes.load(name)?;
        let auto = published.is_some();
        let ready = match published {
            Some(p) => p,
            None => ready_branches(&meta).await,
        };
        if ready.is_empty() {
            return Ok(json!({ "ok": false, "message": "There is nothing to merge.", "host": [] }));
        }
        let project = meta.project.clone().unwrap_or_default();
        for b in &ready {
            let branch = b["branch"].as_str().unwrap_or("");
            let sha = b["sha"].as_str();
            // Check and merge the same commit, even if the agent pushes again.
            let d = gitremote::diff(&project, name, branch, meta.base_branch.as_deref(), sha).await?;
            let host: Vec<String> = d["files"].as_array().into_iter().flatten()
                .filter(|f| f["runsOnHost"] == true).filter_map(|f| f["file"].as_str().map(str::to_string)).collect();
            if !host.is_empty() && !force {
                return Ok(json!({ "ok": false, "host": host,
                                  "message": format!("It changes files that run on your machine ({}).", host.join(", ")) }));
            }
            let result = gitremote::merge(&project, name, branch, meta.base_branch.as_deref(), sha).await?;
            if result["ok"] != true {
                return Ok(json!({ "ok": false, "host": [], "message": result["message"] }));
            }
            let mut fields = json!({ "sandbox": name, "branch": branch });
            if auto {
                fields["auto"] = json!(true);
            }
            audit(&self.sandboxes.state, "merge", fields);
        }
        self.complete_if_merged(&meta).await?;
        Ok(json!({ "ok": true, "message": "Merged.", "host": [] }))
    }

    async fn complete_if_merged(&self, meta: &Meta) -> Result<()> {
        if meta.issue.is_none() || !ready_branches(meta).await.is_empty() {
            return Ok(());
        }
        let sb = &self.sandboxes;
        let mut current = sb.load(&meta.name)?;
        current.merged = Some(json!({ "at": now_iso() }));
        sb.save(&current)?;
        sb.with_rt(&meta.name, |r| r.note = None);
        sb.stop(&meta.name).await;
        sb.emit(Event::Change(meta.name.clone()));
        Ok(())
    }

    pub async fn deliver(&self, name: &str) {
        let sb = &self.sandboxes;
        if !sb.exists(name) {
            return;
        }
        let Ok(meta) = sb.load(name) else { return };
        if meta.issue.is_none() || meta.delivery.as_deref() != Some("merge") || meta.project.is_none() {
            return;
        }
        let _turn = self.queue.lock().await;
        let ready = ready_branches(&meta).await;
        if ready.is_empty() {
            return;
        }
        let key = ready.iter().map(|b| format!("{}:{}", b["branch"].as_str().unwrap_or(""), b["sha"].as_str().unwrap_or("")))
            .collect::<Vec<_>>().join(" ");
        // Already tried this exact work.
        if sb.with_rt(name, |r| r.delivery_key.as_deref() == Some(&key)) {
            return;
        }
        sb.with_rt(name, |r| r.delivery_key = Some(key));
        let result = match self.merge(name, false, Some(ready)).await {
            Ok(v) => v,
            Err(e) => json!({ "ok": false, "message": e.message }),
        };
        if result["ok"] != true {
            let review = if result["host"].as_array().is_some_and(|h| !h.is_empty()) { " Review it." } else { "" };
            let note = format!("Not merged: {}{review}", result["message"].as_str().unwrap_or(""));
            sb.with_rt(name, |r| r.note = Some(note));
            sb.emit(Event::Change(name.to_string()));
        }
    }
}

impl Drop for Delivery {
    fn drop(&mut self) {
        self.close();
    }
}
