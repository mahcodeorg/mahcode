#include <stdbool.h>

#import <Foundation/Foundation.h>
#import <Security/Security.h>
#import <TargetConditionals.h>
#import <WebKit/WebKit.h>

typedef void (*ReceiveBytes)(void *context, const void *bytes, size_t count);

@interface LegacyOrigin : NSObject <WKURLSchemeHandler, WKNavigationDelegate>
@property(nonatomic, copy) NSURL *origin;
@property(nonatomic, strong) NSData *result;
@property(nonatomic) BOOL finished;
@end

@implementation LegacyOrigin
- (void)webView:(WKWebView *)webView startURLSchemeTask:(id<WKURLSchemeTask>)task {
    if (![task.request.URL isEqual:self.origin]) {
        [task didFailWithError:[NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorResourceUnavailable userInfo:nil]];
        return;
    }
    NSData *body = [@"<!doctype html><meta charset=utf-8>"
        "<meta http-equiv=Content-Security-Policy content=\"default-src 'none'\">"
        dataUsingEncoding:NSUTF8StringEncoding];
    [task didReceiveResponse:[[NSURLResponse alloc] initWithURL:self.origin
        MIMEType:@"text/html" expectedContentLength:(NSInteger)body.length textEncodingName:@"utf-8"]];
    [task didReceiveData:body];
    [task didFinish];
}
- (void)webView:(WKWebView *)webView stopURLSchemeTask:(id<WKURLSchemeTask>)task {}
- (void)webView:(WKWebView *)view didFinishNavigation:(WKNavigation *)navigation {
    if (![view.URL isEqual:self.origin]) {
        self.finished = YES;
        return;
    }
    [view evaluateJavaScript:@"JSON.stringify([localStorage.getItem('mahcode.servers.v1'),"
        "localStorage.getItem('mahcode.selectedServer.v1')])"
        completionHandler:^(id value, NSError *error) {
            if (!error && [value isKindOfClass:NSString.class]) {
                self.result = [value dataUsingEncoding:NSUTF8StringEncoding];
            }
            self.finished = YES;
        }];
}
- (void)webView:(WKWebView *)webView didFailNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    self.finished = YES;
}
- (void)webView:(WKWebView *)webView didFailProvisionalNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    self.finished = YES;
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)webView {
    self.finished = YES;
}
@end

// Called before the Rune window is shown, on the main thread as WebKit requires.
void legacy_apple_list(void *context, ReceiveBytes receive) {
    @autoreleasepool {
        if (!NSThread.isMainThread) return;
        LegacyOrigin *reader = [LegacyOrigin new];
#if TARGET_OS_OSX
        NSString *scheme = @"mahcode-app", *host = @"app";
#else
        NSString *scheme = @"capacitor", *host = @"localhost";
#endif
        reader.origin = [NSURL URLWithString:[NSString stringWithFormat:@"%@://%@/", scheme, host]];
        WKWebViewConfiguration *config = [WKWebViewConfiguration new];
        config.websiteDataStore = [WKWebsiteDataStore defaultDataStore];
        [config setURLSchemeHandler:reader forURLScheme:scheme];
        WKWebView *view = [[WKWebView alloc] initWithFrame:CGRectZero configuration:config];
        view.navigationDelegate = reader;
        [view loadRequest:[NSURLRequest requestWithURL:reader.origin]];
        NSTimeInterval deadline = NSProcessInfo.processInfo.systemUptime + 3.0;
        while (!reader.finished && NSProcessInfo.processInfo.systemUptime < deadline) {
            [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
        }
        view.navigationDelegate = nil;
        [view stopLoading];
        if (reader.result) receive(context, reader.result.bytes, reader.result.length);
    }
}

int32_t legacy_apple_credential(const char *account, const char *service, bool protection,
                                void *context, ReceiveBytes receive) {
    @autoreleasepool {
        NSMutableDictionary *query = [@{
            (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrAccount: @(account),
            (__bridge id)kSecReturnData: @YES,
            (__bridge id)kSecMatchLimit: (__bridge id)kSecMatchLimitOne,
        } mutableCopy];
        if (service) query[(__bridge id)kSecAttrService] = @(service);
#if TARGET_OS_OSX
        if (protection) query[(__bridge id)kSecUseDataProtectionKeychain] = @YES;
#endif
        CFTypeRef found = NULL;
        OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &found);
        NSData *bytes = CFBridgingRelease(found);
        if (status == errSecSuccess && [bytes isKindOfClass:NSData.class]) {
            receive(context, bytes.bytes, bytes.length);
        }
        return status;
    }
}

#if TARGET_OS_OSX
void legacy_apple_insert(const char *account, const char *service, const void *bytes, size_t count) {
    @autoreleasepool {
        // Match Rune's login-keychain namespace. SecItemAdd leaves existing items alone.
        NSDictionary *query = @{
            (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrAccount: @(account),
            (__bridge id)kSecAttrService: @(service),
            (__bridge id)kSecValueData: [NSData dataWithBytes:bytes length:count],
        };
        SecItemAdd((__bridge CFDictionaryRef)query, NULL);
    }
}
#endif
