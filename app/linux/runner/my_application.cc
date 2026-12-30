#include "my_application.h"

#include <flutter_linux/flutter_linux.h>

#ifdef HAVE_GTK_X11
#include <gdk/gdkx.h>
#include <X11/Xatom.h>
#include <unistd.h>

#include <algorithm>
#include <cstdint>
#include <cstring>
#endif

#include "flutter/generated_plugin_registrant.h"

struct _MyApplication {
  GtkApplication parent_instance;
  char** dart_entrypoint_arguments;
};

G_DEFINE_TYPE(MyApplication, my_application, GTK_TYPE_APPLICATION)

#ifdef HAVE_GTK_X11
namespace {

constexpr bool is_game_pid(int64_t pid, pid_t self) {
  return pid > 0 && pid <= INT32_MAX && pid != self;
}

static_assert(is_game_pid(42, 7), "direct child candidate");
static_assert(!is_game_pid(7, 7) && !is_game_pid(-1, 7) && !is_game_pid(0, 7),
              "reject self and non-positive PIDs");
static_assert(!is_game_pid(0x80000000LL, 7), "pid_t is signed");
static_assert(!is_game_pid(0x10000002aLL, 7), "must not truncate to PID 42");

bool is_direct_child(pid_t pid) {
  char path[64];
  g_snprintf(path, sizeof(path), "/proc/%d/status", pid);
  g_autofree gchar* status = nullptr;
  if (!g_file_get_contents(path, &status, nullptr, nullptr)) {
    return false;
  }
  char parent[32];
  g_snprintf(parent, sizeof(parent), "\nPPid:\t%d\n", getpid());
  return std::strstr(status, parent) != nullptr;
}

bool same_launch(pid_t pid, gint64 started) {
  if (started <= 0) return false;
  char path[64];
  g_snprintf(path, sizeof(path), "/proc/%d/stat", pid);
  g_autofree gchar* stat = nullptr;
  if (!g_file_get_contents(path, &stat, nullptr, nullptr)) return false;
  // comm may itself contain spaces and parentheses. starttime is field 22.
  const char* end = std::strrchr(stat, ')');
  if (!end || end[1] != ' ') return false;
  g_auto(GStrv) fields = g_strsplit(end + 2, " ", 21);
  return g_strv_length(fields) >= 20 && g_ascii_strtoll(fields[19], nullptr, 10) == started;
}

bool matches_window(Display* display, Window window, Atom pid_atom, pid_t pid) {
  Atom type;
  int format;
  unsigned long count, remaining;
  unsigned char* data = nullptr;
  if (XGetWindowProperty(display, window, pid_atom, 0, 1, False, XA_CARDINAL,
                         &type, &format, &count, &remaining, &data) != Success) {
    return false;
  }
  // Xlib returns format-32 items as native longs, including on LP64.
  const bool matches = type == XA_CARDINAL && format == 32 && count == 1 &&
                       remaining == 0 &&
                       *reinterpret_cast<unsigned long*>(data) ==
                           static_cast<unsigned long>(pid);
  XFree(data);
  XWindowAttributes attributes;
  return matches && XGetWindowAttributes(display, window, &attributes) &&
         attributes.map_state == IsViewable;
}

bool supports_delete(Display* display, Window window) {
  Atom* protocols = nullptr;
  int count = 0;
  if (!XGetWMProtocols(display, window, &protocols, &count)) {
    return false;
  }
  const Atom delete_window = XInternAtom(display, "WM_DELETE_WINDOW", False);
  const bool supported = std::find(protocols, protocols + count, delete_window) !=
                         protocols + count;
  XFree(protocols);
  return supported;
}

bool request_game_window(gint64 pid, bool close, gint64 started = 0) {
  GdkDisplay* display = gdk_display_get_default();
  if (!GDK_IS_X11_DISPLAY(display) || !is_game_pid(pid, getpid())) {
    return false;
  }
  GdkScreen* screen = gdk_display_get_default_screen(display);
  GdkAtom action = gdk_atom_intern_static_string(
      close ? "_NET_CLOSE_WINDOW" : "_NET_ACTIVE_WINDOW");
  if (!gdk_x11_screen_supports_net_wm_hint(screen, action)) {
    return false;
  }
  Display* xdisplay = gdk_x11_display_get_xdisplay(display);
  const Atom pid_atom = XInternAtom(xdisplay, "_NET_WM_PID", False);
  // GDK exposes the WM's top-level client stack in bottom-to-top order.
  GList* stack = gdk_screen_get_window_stack(screen);
  bool success = false;
  for (GList* item = g_list_last(stack); item; item = item->prev) {
    Window window = gdk_x11_window_get_xid(GDK_WINDOW(item->data));
    // A client can disappear between reading the stack and querying its XID.
    gdk_x11_display_error_trap_push(display);
    // Some WMs forcibly disconnect clients without WM_DELETE_WINDOW support.
    if (!matches_window(xdisplay, window, pid_atom, pid) ||
        (close && !supports_delete(xdisplay, window))) {
      gdk_x11_display_error_trap_pop_ignored(display);
      continue;
    }
    XEvent event{};
    event.xclient.type = ClientMessage;
    event.xclient.window = window;
    event.xclient.message_type =
        gdk_x11_atom_to_xatom_for_display(display, action);
    event.xclient.format = 32;
    event.xclient.data.l[close ? 0 : 1] = gdk_x11_display_get_user_time(display);
    event.xclient.data.l[close ? 1 : 0] = 1;  // EWMH application source.
    const Window root =
        gdk_x11_window_get_xid(gdk_screen_get_root_window(screen));
    const long mask = SubstructureRedirectMask | SubstructureNotifyMask;
    const bool sent = (started ? same_launch(pid, started) : is_direct_child(pid)) &&
                      XSendEvent(xdisplay, root, False, mask, &event);
    success = gdk_x11_display_error_trap_pop(display) == Success && sent;
    break;
  }
  g_list_free_full(stack, g_object_unref);
  return success;
}

}  // namespace
#endif

static void game_window_call(FlMethodChannel* channel, FlMethodCall* call,
                             gpointer user_data) {
  const gchar* method = fl_method_call_get_name(call);
  const bool close = g_str_equal(method, "close");
  if (!close && !g_str_equal(method, "focus")) {
    fl_method_call_respond_not_implemented(call, nullptr);
    return;
  }
  bool success = false;
#ifdef HAVE_GTK_X11
  FlValue* args = fl_method_call_get_args(call);
  success = args && fl_value_get_type(args) == FL_VALUE_TYPE_INT &&
            request_game_window(fl_value_get_int(args), close);
  if (args && fl_value_get_type(args) == FL_VALUE_TYPE_LIST && fl_value_get_length(args) == 2) {
    FlValue* pid = fl_value_get_list_value(args, 0);
    FlValue* stamp = fl_value_get_list_value(args, 1);
    success = fl_value_get_type(pid) == FL_VALUE_TYPE_INT &&
              fl_value_get_type(stamp) == FL_VALUE_TYPE_INT && fl_value_get_int(stamp) > 0 &&
              request_game_window(fl_value_get_int(pid), close, fl_value_get_int(stamp));
  }
#endif
  g_autoptr(FlValue) result = fl_value_new_bool(success);
  fl_method_call_respond_success(call, result, nullptr);
}

static void app_icon_call(FlMethodChannel* channel, FlMethodCall* call,
                          gpointer user_data) {
  FlValue* args = fl_method_call_get_args(call);
  if (!g_str_equal(fl_method_call_get_name(call), "set") || !args ||
      fl_value_get_type(args) != FL_VALUE_TYPE_STRING) {
    fl_method_call_respond_not_implemented(call, nullptr);
    return;
  }
  gboolean applied = gtk_window_set_icon_from_file(
      GTK_WINDOW(user_data), fl_value_get_string(args), nullptr);
  g_autoptr(FlValue) result = fl_value_new_bool(applied);
  fl_method_call_respond_success(call, result, nullptr);
}

// Called when first Flutter frame received.
static void first_frame_cb(MyApplication* self, FlView* view) {
  gtk_widget_show(gtk_widget_get_toplevel(GTK_WIDGET(view)));
}

// Implements GApplication::activate.
static void my_application_activate(GApplication* application) {
  MyApplication* self = MY_APPLICATION(application);

  GtkWindow* window =
      GTK_WINDOW(gtk_application_window_new(GTK_APPLICATION(application)));
  gtk_window_set_default_size(window, 1280, 720);
  gtk_widget_set_size_request(GTK_WIDGET(window), 800, 600);

  // If you want to use a header bar, uncomment the following lines.
  // Header bars are commonly used in GNOME based desktop environments and
  // allow additional widgets to be added to the title bar.
  // See https://docs.gtk.org/gtk3/class.HeaderBar.html
  // GtkHeaderBar* header_bar = GTK_HEADER_BAR(gtk_header_bar_new());
  // gtk_widget_show(GTK_WIDGET(header_bar));
  // gtk_header_bar_set_show_close_button(header_bar, TRUE);
  // gtk_window_set_titlebar(window, GTK_WIDGET(header_bar));

  gtk_window_set_title(window, "Dimensions");

  g_autoptr(FlDartProject) project = fl_dart_project_new();
  fl_dart_project_set_dart_entrypoint_arguments(
      project, self->dart_entrypoint_arguments);

  FlView* view = fl_view_new(project);
  GdkRGBA background_color;
  // Background defaults to black, override it here if necessary, e.g. #00000000
  // for transparent.
  gdk_rgba_parse(&background_color, "#000000");
  fl_view_set_background_color(view, &background_color);
  gtk_widget_show(GTK_WIDGET(view));
  gtk_container_add(GTK_CONTAINER(window), GTK_WIDGET(view));

  // Show the window when Flutter renders.
  // Requires the view to be realized so we can start rendering.
  g_signal_connect_swapped(view, "first-frame", G_CALLBACK(first_frame_cb),
                           self);
  gtk_widget_realize(GTK_WIDGET(view));

  fl_register_plugins(FL_PLUGIN_REGISTRY(view));

  g_autoptr(FlStandardMethodCodec) codec = fl_standard_method_codec_new();
  g_autoptr(FlMethodChannel) icons = fl_method_channel_new(
      fl_engine_get_binary_messenger(fl_view_get_engine(view)),
      "dev.krlite.dimensions/icon", FL_METHOD_CODEC(codec));
  fl_method_channel_set_method_call_handler(icons, app_icon_call, window, nullptr);
  g_autoptr(FlMethodChannel) channel = fl_method_channel_new(
      fl_engine_get_binary_messenger(fl_view_get_engine(view)),
      "dev.krlite.dimensions/game-window", FL_METHOD_CODEC(codec));
  fl_method_channel_set_method_call_handler(channel, game_window_call, nullptr,
                                            nullptr);

  gtk_widget_grab_focus(GTK_WIDGET(view));
}

// Implements GApplication::local_command_line.
static gboolean my_application_local_command_line(GApplication* application,
                                                  gchar*** arguments,
                                                  int* exit_status) {
  MyApplication* self = MY_APPLICATION(application);
  // Strip out the first argument as it is the binary name.
  self->dart_entrypoint_arguments = g_strdupv(*arguments + 1);

  g_autoptr(GError) error = nullptr;
  if (!g_application_register(application, nullptr, &error)) {
    g_warning("Failed to register: %s", error->message);
    *exit_status = 1;
    return TRUE;
  }

  g_application_activate(application);
  *exit_status = 0;

  return TRUE;
}

// Implements GApplication::startup.
static void my_application_startup(GApplication* application) {
  // MyApplication* self = MY_APPLICATION(object);

  // Perform any actions required at application startup.

  G_APPLICATION_CLASS(my_application_parent_class)->startup(application);
}

// Implements GApplication::shutdown.
static void my_application_shutdown(GApplication* application) {
  // MyApplication* self = MY_APPLICATION(object);

  // Perform any actions required at application shutdown.

  G_APPLICATION_CLASS(my_application_parent_class)->shutdown(application);
}

// Implements GObject::dispose.
static void my_application_dispose(GObject* object) {
  MyApplication* self = MY_APPLICATION(object);
  g_clear_pointer(&self->dart_entrypoint_arguments, g_strfreev);
  G_OBJECT_CLASS(my_application_parent_class)->dispose(object);
}

static void my_application_class_init(MyApplicationClass* klass) {
  G_APPLICATION_CLASS(klass)->activate = my_application_activate;
  G_APPLICATION_CLASS(klass)->local_command_line =
      my_application_local_command_line;
  G_APPLICATION_CLASS(klass)->startup = my_application_startup;
  G_APPLICATION_CLASS(klass)->shutdown = my_application_shutdown;
  G_OBJECT_CLASS(klass)->dispose = my_application_dispose;
}

static void my_application_init(MyApplication* self) {}

MyApplication* my_application_new() {
  // Set the program name to the application ID, which helps various systems
  // like GTK and desktop environments map this running application to its
  // corresponding .desktop file. This ensures better integration by allowing
  // the application to be recognized beyond its binary name.
  g_set_prgname(APPLICATION_ID);

  return MY_APPLICATION(g_object_new(my_application_get_type(),
                                     "application-id", APPLICATION_ID, "flags",
                                     G_APPLICATION_NON_UNIQUE, nullptr));
}
