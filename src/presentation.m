// Keep a borderless room display on this Space, without a native fullscreen transition.
#import <AppKit/AppKit.h>

static NSRect saved;
static NSInteger level;
static BOOL showing;
bool present_board(int number, bool show) {
    if (![NSThread isMainThread]) return false;
    NSWindow *w = [NSApp windowWithWindowNumber:number];
    if (!w) return false;
    if (show == showing) return true;
    if (show) {
        NSScreen *screen = w.screen ?: NSScreen.mainScreen;
        if (!screen) return false;
        saved = w.frame;
        level = w.level;
        w.level = NSMainMenuWindowLevel + 1;
        [w setFrame:screen.frame display:YES animate:NO];
    } else {
        w.level = level;
        [w setFrame:saved display:YES animate:NO];
    }
    showing = show;
    return true;
}
