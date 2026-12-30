#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <jni.h>

// GLFW owns the NSWindow and every input callback. These layers have no hit-test view.
static CALayer *plane, *marker, *cursor;
static CALayer *bars[3];

JNIEXPORT jboolean JNICALL Java_GlfwGame_frontmost(JNIEnv *env, jclass type) {
    return NSApp.isActive && NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier == NSRunningApplication.currentApplication.processIdentifier;
}

static CALayer *child(CALayer *parent) {
    CALayer *layer = [CALayer layer];
    [parent addSublayer:layer];
    return layer;
}

JNIEXPORT void JNICALL Java_GlfwSurface_present(JNIEnv *env, jclass type, jlong handle,
        jobject pixels, jfloat x, jfloat y, jfloat position) {
    @autoreleasepool {
        NSWindow *window = (__bridge NSWindow *)(void *)(intptr_t)handle;
        NSView *view = window.contentView;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        if (!plane || !plane.superlayer || plane.superlayer != view.layer) {
            view.wantsLayer = YES;
            plane = child(view.layer);
            plane.geometryFlipped = !view.isFlipped;
            plane.backgroundColor = [NSColor colorWithSRGBRed:.085 green:.113 blue:.16 alpha:1].CGColor;
            plane.masksToBounds = YES;
            marker = child(plane);
            marker.backgroundColor = [NSColor colorWithSRGBRed:.36 green:.77 blue:.98 alpha:1].CGColor;
            marker.cornerRadius = 16;
            for (int i = 0; i < 3; ++i) bars[i] = child(plane);
            cursor = child(plane);
            cursor.backgroundColor = NSColor.whiteColor.CGColor;
            cursor.cornerRadius = 5;
        }
        plane.frame = view.bounds;
        CGFloat w = view.bounds.size.width, h = view.bounds.size.height;
        marker.frame = CGRectMake(w * (.5 + .21 * position) - 16, h / 2 - 16, 32, 32);
        cursor.frame = CGRectMake(x - 5, y - 5, 10, 10);
        if (pixels) {
            // Keep a snapshot of the small HUD, never the window's framebuffer.
            NSData *data = [NSData dataWithBytes:(*env)->GetDirectBufferAddress(env, pixels) length:860 * 96 * 4];
            CGDataProviderRef provider = CGDataProviderCreateWithCFData((__bridge CFDataRef)data);
            CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
            CGImageRef hud = CGImageCreate(860, 96, 8, 32, 860 * 4, space,
                kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Host, provider, NULL, false, kCGRenderingIntentDefault);
            const CGRect crops[] = {{ {300,0}, {260,52} }, { {706,0}, {154,52} }, { {0,52}, {860,44} }};
            for (int i = 0; i < 3; ++i) {
                CGImageRef image = CGImageCreateWithImageInRect(hud, crops[i]);
                bars[i].contents = (__bridge id)image;
                CGImageRelease(image);
            }
            CGImageRelease(hud);
            CGColorSpaceRelease(space);
            CGDataProviderRelease(provider);
        }
        bars[0].frame = CGRectMake(w / 2 - 130, 0, 260, 52);
        bars[1].frame = CGRectMake(w - 154, 0, 154, 52);
        bars[2].frame = CGRectMake(w / 2 - 430, h - 44, 860, 44);
        [CATransaction commit];
    }
}
