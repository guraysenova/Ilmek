#import <AppKit/AppKit.h>
#import <objc/runtime.h>

// A regular app's menu can track on the active Space while its backing
// window stays on the desktop. Only switch policy over a screen-filling
// window on the display where the user opened the menu.
static BOOL otherAppCoversScreen(void) {
    NSPoint mouse = NSEvent.mouseLocation;
    for (NSScreen *screen in NSScreen.screens) {
        if (!NSPointInRect(mouse, screen.frame)) continue;
        CGDirectDisplayID display = [screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
        CGRect bounds = CGDisplayBounds(display);
        NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
        for (NSDictionary *window in windows) {
            if ([window[(id)kCGWindowLayer] intValue] != 0) continue;
            CGRect frame;
            if (!CGRectMakeWithDictionaryRepresentation(
                    (__bridge CFDictionaryRef)window[(id)kCGWindowBounds], &frame)) continue;
            if (!CGRectIntersectsRect(frame, bounds)) continue;
            return CGRectContainsRect(frame, bounds) &&
                [window[(id)kCGWindowOwnerPID] intValue] != NSProcessInfo.processInfo.processIdentifier;
        }
    }
    return NO;
}

@interface IlmekMenuTracking : NSObject
@property BOOL restorePolicy;
@end

@implementation IlmekMenuTracking
- (void)begin:(NSNotification *)note {
    if (NSApp.activationPolicy == NSApplicationActivationPolicyRegular && otherAppCoversScreen()) {
        self.restorePolicy = [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    }
}
- (void)end:(NSNotification *)note {
    if (!self.restorePolicy) return;
    self.restorePolicy = NO;
    // Restoring the Dock icon can activate Ilmek. Leave focus with the
    // full-screen app until a command explicitly requests the dashboard.
    [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
    [NSApp deactivate];
}
@end

void ilmek_track_menu(NSMenu *menu) {
    static char key;
    IlmekMenuTracking *tracker = [IlmekMenuTracking new];
    objc_setAssociatedObject(menu, &key, tracker, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:tracker selector:@selector(begin:) name:NSMenuDidBeginTrackingNotification object:menu];
    [center addObserver:tracker selector:@selector(end:) name:NSMenuDidEndTrackingNotification object:menu];
}
