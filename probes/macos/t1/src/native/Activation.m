#import <AppKit/AppKit.h>
#import <jni.h>
#import <time.h>
#import <unistd.h>

// Use the same system-wide clock as the host; Java nanoTime has no shared epoch.
JNIEXPORT jlong JNICALL Java_T1Game_activationTime(JNIEnv *env, jclass type) {
    if (@available(macOS 14.0, *)) return clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
    return 0;
}

// Called by the socket reader, never the Swing EDT. Only acknowledge the yield
// after AppKit has performed it, not when work was merely queued.
JNIEXPORT jboolean JNICALL Java_T1Game_yieldToParent(JNIEnv *env, jclass type, jint host, jlong click) {
    if (host <= 1 || click <= 0 || [NSThread isMainThread]) return JNI_FALSE;
    __block BOOL yielded = NO;
    dispatch_sync(dispatch_get_main_queue(), ^{
        if (@available(macOS 14.0, *)) {
            if (getppid() != host || !NSApp.isActive || !NSApp.keyWindow ||
                NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != getpid()) return;
            NSRunningApplication *parent = [NSRunningApplication runningApplicationWithProcessIdentifier:host];
            uint64_t now = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
            if (!parent || parent.terminated || now - (uint64_t)click > 750 * NSEC_PER_MSEC) return;
            [NSApp yieldActivationToApplication:parent];
            yielded = YES;
        }
    });
    return yielded;
}
