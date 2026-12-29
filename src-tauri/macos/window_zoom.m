#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>

static NSRect gSavedStandardFrame;
static BOOL gHasSavedFrame = NO;

static BOOL rectsApproxEqual(NSRect a, NSRect b) {
    return fabs(a.origin.x - b.origin.x) <= 2.0 &&
           fabs(a.origin.y - b.origin.y) <= 2.0 &&
           fabs(a.size.width - b.size.width) <= 2.0 &&
           fabs(a.size.height - b.size.height) <= 2.0;
}

void md_toggle_window_zoom(void *ns_window_ptr) {
    if (!ns_window_ptr) {
        return;
    }
    NSWindow *window = (__bridge NSWindow *)ns_window_ptr;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (([window styleMask] & NSWindowStyleMaskFullScreen) != 0) {
            return;
        }
        NSScreen *screen = window.screen ?: [NSScreen mainScreen];
        if (!screen) {
            return;
        }
        NSRect current = window.frame;
        NSRect visible = screen.visibleFrame;
        NSRect dest;

        if (rectsApproxEqual(current, visible)) {
            if (gHasSavedFrame) {
                dest = gSavedStandardFrame;
            } else {
                CGFloat w = MIN(1160.0, visible.size.width);
                CGFloat h = MIN(740.0, visible.size.height);
                dest = NSMakeRect(
                    visible.origin.x + (visible.size.width - w) * 0.5,
                    visible.origin.y + (visible.size.height - h) * 0.5,
                    w,
                    h
                );
            }
        } else {
            gSavedStandardFrame = current;
            gHasSavedFrame = YES;
            dest = visible;
        }

        // Interpolate all four frame edges smoothly together (x, y, width, height)
        // instead of snapping to the top-left corner first during AppKit's zoom loop.
        BOOL reduceMotion = NO;
        NSWorkspace *ws = [NSWorkspace sharedWorkspace];
        if ([ws respondsToSelector:@selector(accessibilityDisplayShouldReduceMotion)]) {
            reduceMotion = [ws accessibilityDisplayShouldReduceMotion];
        }

        if (reduceMotion) {
            [window setFrame:dest display:YES animate:NO];
            return;
        }

        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *context) {
            context.duration = 0.22;
            context.timingFunction = [CAMediaTimingFunction
                functionWithName:kCAMediaTimingFunctionEaseInEaseOut];
            context.allowsImplicitAnimation = YES;
            [[window animator] setFrame:dest display:YES];
        } completionHandler:nil];
    });
}
