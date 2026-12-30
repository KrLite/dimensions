#import <AppKit/AppKit.h>
#import <jni.h>
#import <time.h>
#import <unistd.h>

static BOOL currentParent(jint host) {
    return host > 1 && getppid() == host;
}

// Use the same system-wide clock as the host; Java nanoTime has no shared epoch.
JNIEXPORT jlong JNICALL Java_kr_dimensions_t1_WorkspacePeer_parentActivationTime(JNIEnv *env, jclass type, jint host) {
    if (!currentParent(host)) return 0;
    if (@available(macOS 14.0, *)) return clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
    return 0;
}

// GLFW already runs on the first thread; Swing's EDT is a separate thread.
JNIEXPORT jboolean JNICALL Java_kr_dimensions_t1_WorkspacePeer_yieldToParent(JNIEnv *env, jclass type, jint host, jlong click) {
    if (host <= 1 || click <= 0) return JNI_FALSE;
    __block BOOL yielded = NO;
    void (^handoff)(void) = ^{
        if (@available(macOS 14.0, *)) {
            if (!currentParent(host) || !NSApp.isActive || !NSApp.keyWindow ||
                NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != getpid()) return;
            NSRunningApplication *parent = [NSRunningApplication runningApplicationWithProcessIdentifier:host];
            uint64_t now = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
            if (!parent || parent.terminated || now - (uint64_t)click > 750 * NSEC_PER_MSEC) return;
            [NSApp yieldActivationToApplication:parent];
            yielded = YES;
        }
    };
    if ([NSThread isMainThread]) handoff();
    else dispatch_sync(dispatch_get_main_queue(), handoff);
    return yielded;
}
