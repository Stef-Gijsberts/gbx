// SPDX-License-Identifier: MIT
//! gbx-window: the desktop window of gbx. `gbx` starts the daemon, which
//! serves the web UI on http://127.0.0.1:PORT, and runs `gbx-window URL` with
//! a login URL for it. The window only shows that UI: it keeps navigation on
//! the daemon's origin, opens other links in the default browser, follows the
//! desktop's dark or light preference, and stays a single window per user.

mod instance;
#[path = "../../src/daemon/sidebar.rs"]
mod sidebar;

use std::cell::RefCell;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU16, Ordering};

use gio::prelude::*;
use gtk::gdk;
use gtk::prelude::*;
use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use url::Url;
use webkit2gtk::{
    ContextMenuExt, ContextMenuItem, HitTestResultExt, NavigationPolicyDecision, NavigationPolicyDecisionExt, PolicyDecision, PolicyDecisionExt,
    PolicyDecisionType, URIRequestExt, WebView, WebViewExt,
};

use instance::Instance;

const DARK_PREFERENCE: &str = "gtk-application-prefer-dark-theme";
const APPEARANCE_NAMESPACE: &str = "org.freedesktop.appearance";
const COLOR_SCHEME_KEY: &str = "color-scheme";
// WEBKIT_EDITING_COMMAND_PASTE_AS_PLAIN_TEXT
const PASTE_AS_PLAIN_TEXT: &str = "PasteAsPlainText";

/// The port of the daemon whose UI the window shows. Navigation is allowed
/// to that origin only; a URL handed over by a later `gbx-window` moves it.
static PORT: AtomicU16 = AtomicU16::new(0);

thread_local! {
    // Keep the subscriptions alive for the life of the window.
    static GNOME_APPEARANCE: RefCell<Option<gio::Settings>> = const { RefCell::new(None) };
    static PORTAL_APPEARANCE: RefCell<Option<gio::DBusProxy>> = const { RefCell::new(None) };
}

fn set_color_scheme(settings: &gtk::Settings, scheme: u32) {
    if scheme == 1 || scheme == 2 {
        settings.set_property(DARK_PREFERENCE, scheme == 1);
    } else {
        settings.reset_property(DARK_PREFERENCE);
    }
}

fn gnome_scheme_changed(preferences: &gio::Settings, key: &str) {
    let Some(settings) = gtk::Settings::default() else {
        return;
    };
    let scheme = preferences.string(key);
    set_color_scheme(
        &settings,
        match scheme.as_str() {
            "prefer-dark" => 1,
            "prefer-light" => 2,
            _ => 0,
        },
    );
}

fn watch_gnome_appearance() {
    if GNOME_APPEARANCE.with_borrow(Option::is_some) {
        return;
    }
    let schema = gio::SettingsSchemaSource::default()
        .and_then(|source| source.lookup("org.gnome.desktop.interface", true));
    let Some(schema) = schema.filter(|schema| schema.has_key(COLOR_SCHEME_KEY)) else {
        return;
    };
    let preferences = gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None);
    preferences.connect_changed(Some(COLOR_SCHEME_KEY), gnome_scheme_changed);
    gnome_scheme_changed(&preferences, COLOR_SCHEME_KEY);
    GNOME_APPEARANCE.set(Some(preferences));
}

fn portal_scheme_changed(signal: &str, parameters: &glib::Variant) {
    if signal != "SettingChanged" {
        return;
    }
    let Some((name, key, value)) = parameters.get::<(String, String, glib::Variant)>() else {
        return;
    };
    if name == APPEARANCE_NAMESPACE && key == COLOR_SCHEME_KEY {
        if let (Some(scheme), Some(settings)) = (value.get::<u32>(), gtk::Settings::default()) {
            set_color_scheme(&settings, scheme);
        }
    }
}

fn portal_scheme_read(reply: Result<glib::Variant, glib::Error>) {
    if let Some((boxed,)) = reply.ok().and_then(|reply| reply.get::<(glib::Variant,)>()) {
        // Read wraps values twice. It also works with version 1 of the portal.
        let value = boxed.as_variant().unwrap_or(boxed);
        if let (Some(scheme @ (1 | 2)), Some(settings)) =
            (value.get::<u32>(), gtk::Settings::default())
        {
            set_color_scheme(&settings, scheme);
            return;
        }
    }
    watch_gnome_appearance();
}

fn portal_appearance_ready(proxy: Result<gio::DBusProxy, glib::Error>) {
    let Ok(proxy) = proxy else {
        watch_gnome_appearance();
        return;
    };
    proxy.connect_g_signal(|_, _sender, signal, parameters| {
        portal_scheme_changed(signal, parameters)
    });
    proxy.call(
        "Read",
        Some(&(APPEARANCE_NAMESPACE, COLOR_SCHEME_KEY).to_variant()),
        gio::DBusCallFlags::NONE,
        1500,
        None::<&gio::Cancellable>,
        portal_scheme_read,
    );
    PORTAL_APPEARANCE.set(Some(proxy));
}

fn watch_desktop_appearance() {
    if std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| desktop.contains("GNOME")) {
        watch_gnome_appearance();
    }
    gio::DBusProxy::for_bus(
        gio::BusType::Session,
        gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES,
        None,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
        None::<&gio::Cancellable>,
        portal_appearance_ready,
    );
}

/// The port of an http URL on `host` without userinfo, as the daemon and its
/// artifact servers use.
fn http_port(url: &str, host: &str) -> Option<u16> {
    let url = Url::parse(url).ok()?;
    if url.scheme() != "http"
        || url.host_str() != Some(host)
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.port().filter(|&port| port > 0)
}

fn loopback_port(url: &str) -> Option<u16> {
    http_port(url, "127.0.0.1")
}

/// Whether a navigation may stay in the window. WebKitGTK asks for every
/// frame and does not say which, so besides the daemon's origin this allows
/// http://localhost:*, where the UI frames artifacts (each on a port of its
/// own; the UI's CSP allows frame-src http://localhost:* only). The UI never
/// navigates the main frame there, and the sandboxed artifact frames cannot.
fn navigation_allowed(url: &str, port: u16) -> bool {
    loopback_port(url) == Some(port) || http_port(url, "localhost").is_some()
}

fn decide_policy(_view: &WebView, decision: &PolicyDecision, kind: PolicyDecisionType) -> bool {
    if kind != PolicyDecisionType::NavigationAction && kind != PolicyDecisionType::NewWindowAction {
        return false;
    }
    let Some(action) = decision
        .downcast_ref::<NavigationPolicyDecision>()
        .and_then(|decision| decision.navigation_action())
    else {
        return false;
    };
    let url = action
        .request()
        .and_then(|request| request.uri())
        .map(|uri| uri.to_string())
        .unwrap_or_default();
    if kind == PolicyDecisionType::NavigationAction
        && navigation_allowed(&url, PORT.load(Ordering::Relaxed))
    {
        return false;
    }

    if action.is_user_gesture() && (url.starts_with("http://") || url.starts_with("https://")) {
        let _ = gio::AppInfo::launch_default_for_uri(&url, None::<&gio::AppLaunchContext>);
    }
    decision.ignore();
    true
}

struct Target {
    url: Url,
    project: String,
    sandbox: Option<String>,
}

impl Target {
    // Context menus apply only to plain item links. Keyboard shortcuts
    // also work from subviews of the current item.
    fn parse(uri: &str, port: u16, plain: bool) -> Option<Self> {
        let mut url = Url::parse(uri).ok()?;
        if loopback_port(uri) != Some(port) || url.path() != "/" || (plain && url.fragment().is_some()) {
            return None;
        }
        let mut project = None;
        let mut sandbox = None;
        for (key, value) in url.query_pairs() {
            match key.as_ref() {
                "project" if project.is_none() && !value.is_empty() => project = Some(value.into_owned()),
                "sandbox" if sandbox.is_none() && !value.is_empty() => sandbox = Some(value.into_owned()),
                "view" | "branch" if !plain => {}
                _ => return None,
            }
        }
        url.set_query(None);
        url.set_fragment(None);
        Some(Self { url, project: project?, sandbox })
    }

    fn destination(&self, view: &str) -> Url {
        let mut url = self.url.clone();
        url.query_pairs_mut().append_pair("project", &self.project);
        if !matches!(view, "issue" | "launch") {
            if let Some(name) = &self.sandbox {
                url.query_pairs_mut().append_pair("sandbox", name);
            }
        }
        if !view.is_empty() {
            url.query_pairs_mut().append_pair("view", view);
        }
        url
    }
}

fn shortcut(view: &WebView, event: &gdk::EventKey) -> glib::Propagation {
    use gdk::keys::constants as keys;
    use glib::Propagation::{Proceed, Stop};
    let modifiers = event.state() & gtk::accelerator_get_default_mod_mask();
    if modifiers != gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK {
        return Proceed;
    }
    let key = event.keyval().to_lower();
    if key == keys::v {
        view.execute_editing_command(PASTE_AS_PLAIN_TEXT);
        return Stop;
    }
    let port = PORT.load(Ordering::Relaxed);
    let Some(target) = view.uri().and_then(|uri| Target::parse(&uri, port, false)) else {
        return Proceed;
    };
    let page = match key {
        keys::n => "launch",
        keys::i => "issue",
        keys::r if target.sandbox.is_some() => "review",
        keys::t if target.sandbox.is_some() => "",
        _ => return Proceed,
    };
    view.load_uri(target.destination(page).as_str());
    Stop
}

fn item_actions(view: &WebView, menu: &webkit2gtk::ContextMenu, target: Target, port: u16) {
    let entries = if target.sandbox.is_some() { sidebar::SANDBOX } else { sidebar::PROJECT };
    menu.prepend(&ContextMenuItem::new_separator());
    let mut actions = entries.to_vec();
    if target.sandbox.is_some() {
        actions.push(("copy", "Copy sandbox name"));
    } else {
        actions.push(("folder", "Open repository folder"));
        actions.push(("copy", "Copy project path"));
    }
    let target = std::rc::Rc::new(target);
    for (page, label) in actions.into_iter().rev() {
        let action = gio::SimpleAction::new(if page.is_empty() { "terminal" } else { page }, None);
        let weak = view.downgrade();
        let target = target.clone();
        action.connect_activate(move |_, _| {
            let Some(view) = weak.upgrade().filter(|_| PORT.load(Ordering::Relaxed) == port) else {
                return;
            };
            match page {
                "copy" => gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD)
                    .set_text(target.sandbox.as_deref().unwrap_or(&target.project)),
                "folder" => {
                    // A link may originate in a preview. Never dispatch a
                    // supplied URL or launch a file with its associated app.
                    let path = std::path::Path::new(&target.project);
                    if path.is_absolute() && path.is_dir() {
                        if let Some(app) = gio::AppInfo::default_for_type("inode/directory", false) {
                            let _ = app.launch(&[gio::File::for_path(path)], None::<&gio::AppLaunchContext>);
                        }
                    }
                }
                _ => view.load_uri(target.destination(page).as_str()),
            }
        });
        menu.prepend(&ContextMenuItem::from_gaction(&action, label, None));
    }
}

fn install_handlers(view: &WebView) {
    // wry connects decide-policy for Tauri's navigation hooks and settles
    // every navigation itself, so a handler connected after it would never
    // run. This window has no other use for those hooks: replace them.
    let signal = glib::subclass::signal::SignalId::lookup("decide-policy", WebView::static_type())
        .expect("WebKitWebView has decide-policy");
    // SAFETY: disconnects handlers of a signal that exists on this instance.
    unsafe {
        use glib::translate::{IntoGlib, ToGlibPtr};
        let instance: *mut webkit2gtk::ffi::WebKitWebView = view.to_glib_none().0;
        glib::gobject_ffi::g_signal_handlers_disconnect_matched(
            instance.cast(),
            glib::gobject_ffi::G_SIGNAL_MATCH_ID,
            signal.into_glib(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
    }
    view.connect_decide_policy(decide_policy);
    view.connect_key_press_event(shortcut);
    view.connect_context_menu(|view, menu, _, hit| {
        let port = PORT.load(Ordering::Relaxed);
        if let Some(target) = hit.link_uri().and_then(|uri| Target::parse(&uri, port, true)) {
            item_actions(view, menu, target, port);
        }
        false
    });
}

fn open(view: &WebView, url: &str, port: u16) {
    PORT.store(port, Ordering::Relaxed);
    view.load_uri(url);
    if let Some(window) = view.toplevel().and_downcast::<gtk::Window>() {
        window.present();
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.into_string().unwrap_or_default())
        .collect();
    let (url, port) = match args.as_slice() {
        [url] => match loopback_port(url) {
            Some(port) => (url.clone(), port),
            None => return usage(),
        },
        _ => return usage(),
    };

    let primary = match instance::socket_dir().and_then(|dir| instance::claim(&dir, &url)) {
        Ok(Instance::HandedOff) => return ExitCode::SUCCESS,
        Ok(Instance::Primary(listener, path)) => Some((listener, path)),
        Err(err) => {
            eprintln!("gbx-window: cannot reach another gbx window: {err}");
            None
        }
    };
    let socket = primary.as_ref().map(|(_, path)| path.clone());

    // Tauri panics without a display; say so plainly, as GTK would.
    if let Err(err) = gtk::init() {
        eprintln!("gbx-window: {err}");
        if let Some(socket) = &socket {
            let _ = std::fs::remove_file(socket);
        }
        return ExitCode::FAILURE;
    }

    // Tauri requires a build-time icon. Leave the runtime icon to the desktop.
    let mut context = tauri::generate_context!();
    context.set_default_window_icon(None);

    let app = tauri::Builder::default()
        .setup(move |app| {
            watch_desktop_appearance();
            // Start blank and load the UI once our navigation policy is in place.
            let window = WebviewWindowBuilder::new(
                app,
                "main",
                WebviewUrl::External("about:blank".parse().expect("valid URL")),
            )
            .title("gbx")
            .inner_size(1200.0, 800.0)
            .build()?;
            window.with_webview(move |view| {
                let view = view.inner();
                install_handlers(&view);
                open(&view, &url, port);
            })?;

            if let Some((listener, _)) = primary {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    for stream in listener.incoming().flatten() {
                        let _ = instance::answer(stream, |url| {
                            let Some(port) = loopback_port(&url) else {
                                return false;
                            };
                            let Some(window) = handle.get_webview_window("main") else {
                                return false;
                            };
                            window
                                .with_webview(move |view| open(&view.inner(), &url, port))
                                .is_ok()
                        });
                    }
                });
            }
            Ok(())
        })
        .build(context)
        .expect("cannot start the gbx window");

    app.run(move |_, event| {
        if let (RunEvent::Exit, Some(socket)) = (event, &socket) {
            let _ = std::fs::remove_file(socket);
        }
    });
    ExitCode::SUCCESS
}

fn usage() -> ExitCode {
    eprintln!("Launch gbx through the gbx command.");
    ExitCode::from(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_target_only_item_links_on_the_active_daemon() {
        let project = "http://127.0.0.1:4173/?project=%2Fa%26b";
        let sandbox = format!("{project}&sandbox=box");
        for (uri, kind) in [(project, "project"), (sandbox.as_str(), "sandbox")] {
            let target = Target::parse(uri, 4173, true).unwrap();
            let url = target.destination(&format!("remove-{kind}"));
            assert_eq!(url.as_str(), format!("{uri}&view=remove-{kind}"));
        }
        assert!(Target::parse(project, 4174, true).is_none());
        assert!(Target::parse("http://localhost:4173/?project=x", 4173, true).is_none());
        let review = format!("{sandbox}&view=review&branch=main");
        assert!(Target::parse(&review, 4173, true).is_none());
        let target = Target::parse(&review, 4173, false).unwrap();
        assert_eq!(target.destination("issue").as_str(), format!("{project}&view=issue"));
        assert_eq!(target.destination("").as_str(), sandbox);
    }

    #[test]
    fn accepts_only_the_daemon_url() {
        assert_eq!(loopback_port("http://127.0.0.1:4173/login?token=abc"), Some(4173));
        assert_eq!(loopback_port("http://127.0.0.1:4173"), Some(4173));
        assert_eq!(loopback_port("http://127.0.0.1/"), None);
        assert_eq!(loopback_port("http://127.0.0.1:0/"), None);
        assert_eq!(loopback_port("https://127.0.0.1:4173/"), None);
        assert_eq!(loopback_port("http://localhost:4173/"), None);
        assert_eq!(loopback_port("http://user@127.0.0.1:4173/"), None);
        assert_eq!(loopback_port("http://user:pw@127.0.0.1:4173/"), None);
        assert_eq!(loopback_port("http://127.0.0.1.evil:4173/"), None);
        assert_eq!(loopback_port("/login"), None);
        assert_eq!(loopback_port(""), None);
    }

    #[test]
    fn navigation_stays_on_the_daemon_and_artifacts() {
        assert!(navigation_allowed("http://127.0.0.1:4173/x", 4173));
        assert!(!navigation_allowed("http://127.0.0.1:4174/x", 4173));
        assert!(navigation_allowed("http://localhost:39001/a.html/?v=1", 4173));
        assert!(!navigation_allowed("https://example.com/", 4173));
        assert!(!navigation_allowed("http://localhost/", 4173));
        assert!(!navigation_allowed("about:blank", 4173));
    }
}
