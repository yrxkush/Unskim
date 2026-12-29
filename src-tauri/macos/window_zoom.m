#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>

@interface MDZoomState : NSObject
@property (nonatomic, assign) NSRect savedStandardFrame;
@property (nonatomic, assign) BOOL hasSavedFrame;
@property (nonatomic, assign) BOOL animating;
@property (nonatomic, assign) NSRect targetFrame;
@property (nonatomic, assign) NSUInteger generation;
@end

@implementation MDZoomState
@end

static NSMapTable<NSWindow *, MDZoomState *> *gZoomStates = nil;

static MDZoomState *zoomStateForWindow(NSWindow *window) {
    if (!gZoomStates) {
        gZoomStates = [NSMapTable weakToStrongObjectsMapTable];
    }
    MDZoomState *state = [gZoomStates objectForKey:window];
    if (!state) {
        state = [[MDZoomState alloc] init];
        [gZoomStates setObject:state forKey:window];
    }
    return state;
}

static BOOL rectsApproxEqual(NSRect a, NSRect b) {
    return fabs(a.origin.x - b.origin.x) <= 2.0 &&
           fabs(a.origin.y - b.origin.y) <= 2.0 &&
           fabs(a.size.width - b.size.width) <= 2.0 &&
           fabs(a.size.height - b.size.height) <= 2.0;
}

static NSRect clampFrameToScreen(NSRect candidate, NSWindow *window, NSRect fallbackVisible) {
    NSRect chosenVisible = fallbackVisible;
    BOOL intersectsAny = NO;
    for (NSScreen *s in [NSScreen screens]) {
        NSRect vf = s.visibleFrame;
        if (NSIntersectsRect(candidate, vf)) {
            chosenVisible = vf;
            intersectsAny = YES;
            break;
        }
    }
    if (!intersectsAny) {
        return fallbackVisible;
    }

    NSSize minSize = window.minSize;
    CGFloat w = MAX(minSize.width, MIN(candidate.size.width, chosenVisible.size.width));
    CGFloat h = MAX(minSize.height, MIN(candidate.size.height, chosenVisible.size.height));
    CGFloat x = MAX(chosenVisible.origin.x,
                    MIN(candidate.origin.x, NSMaxX(chosenVisible) - w));
    CGFloat y = MAX(chosenVisible.origin.y,
                    MIN(candidate.origin.y, NSMaxY(chosenVisible) - h));
    return NSMakeRect(x, y, w, h);
}

static NSRect fallbackStandardFrame(NSWindow *window, NSRect visible) {
    NSSize minSize = window.minSize;
    CGFloat w = MAX(minSize.width, MIN(1160.0, visible.size.width));
    CGFloat h = MAX(minSize.height, MIN(740.0, visible.size.height));
    return NSMakeRect(
        visible.origin.x + (visible.size.width - w) * 0.5,
        visible.origin.y + (visible.size.height - h) * 0.5,
        w,
        h
    );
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
        MDZoomState *state = zoomStateForWindow(window);
        NSRect current = window.frame;
        NSRect visible = screen.visibleFrame;
        // Compare against targetFrame while animating so rapid double-clicks reverse
        // cleanly instead of saving a half-animated frame as the restore size.
        NSRect reference = state.animating ? state.targetFrame : current;
        NSRect dest;

        if (rectsApproxEqual(reference, visible)) {
            if (state.hasSavedFrame) {
                dest = clampFrameToScreen(state.savedStandardFrame, window, visible);
            } else {
                dest = fallbackStandardFrame(window, visible);
            }
        } else {
            if (!state.animating) {
                state.savedStandardFrame = current;
                state.hasSavedFrame = YES;
            }
            dest = visible;
        }

        // Interpolate all four frame edges smoothly together (x, y, width, height)
        // instead of snapping to the top-left corner first during AppKit's zoom loop.
        BOOL reduceMotion = NO;
        NSWorkspace *ws = [NSWorkspace sharedWorkspace];
        if ([ws respondsToSelector:@selector(accessibilityDisplayShouldReduceMotion)]) {
            reduceMotion = [ws accessibilityDisplayShouldReduceMotion];
        }

        NSUInteger myGen = ++state.generation;
        state.targetFrame = dest;

        if (reduceMotion) {
            state.animating = NO;
            [window setFrame:dest display:YES animate:NO];
            return;
        }

        state.animating = YES;
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *context) {
            context.duration = 0.22;
            context.timingFunction = [CAMediaTimingFunction
                functionWithName:kCAMediaTimingFunctionEaseInEaseOut];
            context.allowsImplicitAnimation = YES;
            [[window animator] setFrame:dest display:YES];
        } completionHandler:^{
            if (state.generation == myGen) {
                state.animating = NO;
            }
        }];
    });
}
