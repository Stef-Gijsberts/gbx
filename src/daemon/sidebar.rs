// SPDX-License-Identifier: MIT

// Both the server-rendered sidebar and the desktop context menu navigate
// to these views. Only a submitted form may change project or sandbox state.
pub const PROJECT: &[(&str, &str)] = &[
    ("launch", "Create sandbox"),
    ("issue", "Add issue"),
    ("queue", "Pause or resume queue"),
    ("project-settings", "Project settings"),
    ("remove-project", "Remove project…"),
];

pub const SANDBOX: &[(&str, &str)] = &[
    ("", "Terminal sessions"),
    ("review", "Review changes"),
    ("rename", "Rename"),
    ("power", "Start or stop sandbox"),
    ("push", "Publish branches"),
    ("remove-sandbox", "Delete sandbox…"),
];
