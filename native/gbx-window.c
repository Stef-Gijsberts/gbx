/* SPDX-License-Identifier: MIT */
#include <gdk/gdkkeysyms.h>
#include <gtk/gtk.h>
#include <webkit2/webkit2.h>

static const char dark_preference[] = "gtk-application-prefer-dark-theme";
static const char appearance_namespace[] = "org.freedesktop.appearance";
static const char color_scheme_key[] = "color-scheme";

static void
set_color_scheme(GtkSettings *settings, guint32 scheme)
{
    if (scheme == 1 || scheme == 2)
        g_object_set(settings, dark_preference, scheme == 1, NULL);
    else
        gtk_settings_reset_property(settings, dark_preference);
}

static void
gnome_scheme_changed(GSettings *preferences, const gchar *key, GtkSettings *settings)
{
    g_autofree char *scheme = g_settings_get_string(preferences, key);
    set_color_scheme(settings, g_strcmp0(scheme, "prefer-dark") == 0 ? 1 :
                               g_strcmp0(scheme, "prefer-light") == 0 ? 2 : 0);
}

static gboolean
watch_gnome_appearance(GtkApplication *app, GtkSettings *settings)
{
    if (g_object_get_data(G_OBJECT(app), "gbx-gnome-appearance"))
        return TRUE;
    GSettingsSchemaSource *source = g_settings_schema_source_get_default();
    g_autoptr(GSettingsSchema) schema = source
        ? g_settings_schema_source_lookup(source, "org.gnome.desktop.interface", TRUE) : NULL;
    if (!schema || !g_settings_schema_has_key(schema, color_scheme_key))
        return FALSE;

    GSettings *preferences = g_settings_new_full(schema, NULL, NULL);
    g_object_set_data_full(G_OBJECT(app), "gbx-gnome-appearance", preferences, g_object_unref);
    g_signal_connect_object(preferences, "changed::color-scheme", G_CALLBACK(gnome_scheme_changed), settings, 0);
    gnome_scheme_changed(preferences, color_scheme_key, settings);
    return TRUE;
}

static void
portal_scheme_changed(GDBusProxy *proxy G_GNUC_UNUSED, gchar *sender G_GNUC_UNUSED,
                      gchar *signal, GVariant *parameters, GtkSettings *settings)
{
    if (g_strcmp0(signal, "SettingChanged") != 0 ||
        !g_variant_is_of_type(parameters, G_VARIANT_TYPE("(ssv)")))
        return;
    const gchar *name, *key;
    g_autoptr(GVariant) value = NULL;
    g_variant_get(parameters, "(&s&sv)", &name, &key, &value);
    if (g_str_equal(name, appearance_namespace) && g_str_equal(key, color_scheme_key) &&
        g_variant_is_of_type(value, G_VARIANT_TYPE_UINT32))
        set_color_scheme(settings, g_variant_get_uint32(value));
}

static void
portal_scheme_read(GObject *source, GAsyncResult *result, gpointer data)
{
    g_autoptr(GtkApplication) app = data;
    GtkSettings *settings = gtk_settings_get_default();
    g_autoptr(GVariant) reply = g_dbus_proxy_call_finish(G_DBUS_PROXY(source), result, NULL);
    if (reply && g_variant_is_of_type(reply, G_VARIANT_TYPE("(v)"))) {
        g_autoptr(GVariant) boxed = NULL;
        g_variant_get(reply, "(v)", &boxed);
        /* Read wraps values twice. It also works with version 1 of the portal. */
        g_autoptr(GVariant) value = g_variant_is_of_type(boxed, G_VARIANT_TYPE_VARIANT)
            ? g_variant_get_variant(boxed) : g_variant_ref(boxed);
        if (g_variant_is_of_type(value, G_VARIANT_TYPE_UINT32)) {
            guint32 scheme = g_variant_get_uint32(value);
            if (scheme == 1 || scheme == 2) {
                set_color_scheme(settings, scheme);
                return;
            }
        }
    }
    watch_gnome_appearance(app, settings);
}

static void
portal_appearance_ready(GObject *source G_GNUC_UNUSED, GAsyncResult *result, gpointer data)
{
    g_autoptr(GtkApplication) app = data;
    GtkSettings *settings = gtk_settings_get_default();
    GDBusProxy *proxy = g_dbus_proxy_new_for_bus_finish(result, NULL);
    if (!proxy) {
        watch_gnome_appearance(app, settings);
        return;
    }
    g_object_set_data_full(G_OBJECT(app), "gbx-portal-appearance", proxy, g_object_unref);
    g_signal_connect_object(proxy, "g-signal", G_CALLBACK(portal_scheme_changed), settings, 0);
    g_dbus_proxy_call(proxy, "Read", g_variant_new("(ss)", appearance_namespace, color_scheme_key),
                      G_DBUS_CALL_FLAGS_NONE, 1500, NULL, portal_scheme_read, g_object_ref(app));
}

static void
watch_desktop_appearance(GtkApplication *app, gpointer data G_GNUC_UNUSED)
{
    const char *desktop = g_getenv("XDG_CURRENT_DESKTOP");
    if (desktop && g_strrstr(desktop, "GNOME"))
        watch_gnome_appearance(app, gtk_settings_get_default());
    g_dbus_proxy_new_for_bus(G_BUS_TYPE_SESSION, G_DBUS_PROXY_FLAGS_DO_NOT_LOAD_PROPERTIES, NULL,
                             "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
                             "org.freedesktop.portal.Settings", NULL, portal_appearance_ready, g_object_ref(app));
}

static int
loopback_port(const char *url)
{
    GUri *uri = url ? g_uri_parse(url, G_URI_FLAGS_NONE, NULL) : NULL;
    int port = -1;
    if (uri && g_strcmp0(g_uri_get_scheme(uri), "http") == 0 &&
        g_strcmp0(g_uri_get_host(uri), "127.0.0.1") == 0 &&
        !g_uri_get_userinfo(uri))
        port = g_uri_get_port(uri);
    if (uri)
        g_uri_unref(uri);
    return port;
}

static gboolean
decide_policy(WebKitWebView *view, WebKitPolicyDecision *decision,
              WebKitPolicyDecisionType type, gpointer data G_GNUC_UNUSED)
{
    if (type != WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION &&
        type != WEBKIT_POLICY_DECISION_TYPE_NEW_WINDOW_ACTION)
        return FALSE;

    WebKitNavigationAction *action = webkit_navigation_policy_decision_get_navigation_action(
        WEBKIT_NAVIGATION_POLICY_DECISION(decision));
    const char *url = webkit_uri_request_get_uri(webkit_navigation_action_get_request(action));
    int port = GPOINTER_TO_INT(g_object_get_data(G_OBJECT(view), "gbx-port"));
    if (type == WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION && loopback_port(url) == port)
        return FALSE;

    if (webkit_navigation_action_is_user_gesture(action) &&
        (g_str_has_prefix(url, "http://") || g_str_has_prefix(url, "https://")))
        g_app_info_launch_default_for_uri(url, NULL, NULL);
    webkit_policy_decision_ignore(decision);
    return TRUE;
}

static gboolean
paste_shortcut(WebKitWebView *view, GdkEventKey *event, gpointer data G_GNUC_UNUSED)
{
    GdkModifierType modifiers = event->state & gtk_accelerator_get_default_mod_mask();
    if (modifiers != (GDK_CONTROL_MASK | GDK_SHIFT_MASK) ||
        gdk_keyval_to_lower(event->keyval) != GDK_KEY_v)
        return FALSE;
    webkit_web_view_execute_editing_command(view, WEBKIT_EDITING_COMMAND_PASTE_AS_PLAIN_TEXT);
    return TRUE;
}

static void
open_window(GtkApplication *app, GFile **files, gint count,
            const gchar *hint G_GNUC_UNUSED, gpointer data G_GNUC_UNUSED)
{
    if (count != 1)
        return;
    g_autofree char *url = g_file_get_uri(files[0]);
    int port = loopback_port(url);
    if (port <= 0)
        return;

    GtkWindow *window = gtk_application_get_active_window(app);
    GtkWidget *view;
    if (!window) {
        window = GTK_WINDOW(gtk_application_window_new(app));
        gtk_window_set_title(window, "gbx");
        gtk_window_set_default_size(window, 1200, 800);
        view = webkit_web_view_new();
        g_signal_connect(view, "decide-policy", G_CALLBACK(decide_policy), NULL);
        g_signal_connect(view, "key-press-event", G_CALLBACK(paste_shortcut), NULL);
        gtk_container_add(GTK_CONTAINER(window), view);
    } else {
        view = gtk_bin_get_child(GTK_BIN(window));
    }
    g_object_set_data(G_OBJECT(view), "gbx-port", GINT_TO_POINTER(port));
    webkit_web_view_load_uri(WEBKIT_WEB_VIEW(view), url);
    gtk_widget_show_all(GTK_WIDGET(window));
    gtk_window_present(window);
}

int
main(int argc, char **argv)
{
    if (argc != 2 || loopback_port(argv[1]) <= 0) {
        g_printerr("Launch gbx through the gbx command.\n");
        return 2;
    }
    g_autoptr(GtkApplication) app = gtk_application_new("io.github.StefGijsberts.gbx",
                                                       G_APPLICATION_HANDLES_OPEN);
    g_signal_connect(app, "startup", G_CALLBACK(watch_desktop_appearance), NULL);
    g_signal_connect(app, "open", G_CALLBACK(open_window), NULL);
    return g_application_run(G_APPLICATION(app), argc, argv);
}
