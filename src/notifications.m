#import <UserNotifications/UserNotifications.h>

@interface IlmekNotifications : NSObject <UNUserNotificationCenterDelegate>
@end

@implementation IlmekNotifications
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))completion {
    if (@available(macOS 11.0, *)) {
        completion(UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionList);
    } else {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        completion(UNNotificationPresentationOptionAlert);
#pragma clang diagnostic pop
    }
}
@end

void dashboard_notify(const char *body) {
    @autoreleasepool {
        NSString *message = [NSString stringWithUTF8String:body];
        if (!NSBundle.mainBundle.bundleIdentifier) return;
        dispatch_async(dispatch_get_main_queue(), ^{
            static IlmekNotifications *delegate;
            if (!delegate) delegate = [IlmekNotifications new];
            UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
            center.delegate = delegate;
            [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert
                                  completionHandler:^(BOOL allowed, NSError *error) {
                if (error || !allowed) return;
                UNMutableNotificationContent *content = [UNMutableNotificationContent new];
                content.title = @"Ilmek";
                content.body = message;
                UNNotificationRequest *request =
                    [UNNotificationRequest requestWithIdentifier:NSUUID.UUID.UUIDString
                                                        content:content trigger:nil];
                [center addNotificationRequest:request withCompletionHandler:nil];
            }];
        });
    }
}
