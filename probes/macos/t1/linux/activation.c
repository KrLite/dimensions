#include <jni.h>
#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <stdint.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>

static uint64_t monotonic_ns(void) {
    struct timespec value;
    if (clock_gettime(CLOCK_MONOTONIC, &value) != 0) return 0;
    return (uint64_t)value.tv_sec * 1000000000ULL + (uint64_t)value.tv_nsec;
}

static int current_parent(jint host) {
    return host > 1 && getppid() == (pid_t)host;
}

static pid_t window_pid(Display *display, Window window, Atom pid_atom) {
    Atom actual_type;
    int actual_format;
    unsigned long count;
    unsigned long remaining;
    unsigned char *data = NULL;
    pid_t result = -1;
    if (XGetWindowProperty(display, window, pid_atom, 0, 1, False, XA_CARDINAL,
                           &actual_type, &actual_format, &count, &remaining, &data) == Success
        && data != NULL && actual_type == XA_CARDINAL && actual_format == 32 && count == 1)
        result = (pid_t)*(unsigned long *)data;
    if (data != NULL) XFree(data);
    return result;
}

JNIEXPORT jlong JNICALL Java_kr_dimensions_t1_WorkspacePeer_parentActivationTime(
        JNIEnv *env, jclass type, jint host) {
    (void)env;
    (void)type;
    return current_parent(host) ? (jlong)monotonic_ns() : 0;
}

JNIEXPORT jboolean JNICALL Java_kr_dimensions_t1_WorkspacePeer_yieldToParent(
        JNIEnv *env, jclass type, jint host, jlong click) {
    (void)env;
    (void)type;
    if (!current_parent(host) || click <= 0) return JNI_FALSE;
    uint64_t now = monotonic_ns();
    if (now == 0 || (uint64_t)click > now || now - (uint64_t)click > 750000000ULL) return JNI_FALSE;

    Display *display = XOpenDisplay(NULL);
    if (display == NULL) return JNI_FALSE;
    Atom pid_atom = XInternAtom(display, "_NET_WM_PID", True);
    if (pid_atom == None) {
        XCloseDisplay(display);
        return JNI_FALSE;
    }

    Window focused;
    int revert;
    XGetInputFocus(display, &focused, &revert);
    while (focused != None && focused != PointerRoot && window_pid(display, focused, pid_atom) < 0) {
        Window root_return;
        Window parent;
        Window *children = NULL;
        unsigned int count = 0;
        if (!XQueryTree(display, focused, &root_return, &parent, &children, &count)) break;
        if (children != NULL) XFree(children);
        if (parent == None || parent == focused) break;
        focused = parent;
    }
    if (focused == None || focused == PointerRoot || window_pid(display, focused, pid_atom) != getpid()) {
        XCloseDisplay(display);
        return JNI_FALSE;
    }

    const char *id = getenv("T1_HOST_WINDOW");
    Window parent = id ? strtoul(id, NULL, 0) : None;
    if (parent == None || !current_parent(host)) {
        XCloseDisplay(display);
        return JNI_FALSE;
    }
    XRaiseWindow(display, parent);
    XSetInputFocus(display, parent, RevertToParent, CurrentTime);
    XSync(display, False);
    Window result;
    XGetInputFocus(display, &result, &revert);
    XCloseDisplay(display);
    return result == parent ? JNI_TRUE : JNI_FALSE;
}
