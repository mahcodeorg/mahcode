#import <AppKit/AppKit.h>
#import <Security/Security.h>
#import <WebKit/WebKit.h>

@interface Seed : NSObject <WKURLSchemeHandler, WKNavigationDelegate>
@property(nonatomic) BOOL saved;
@end
@implementation Seed
- (void)webView:(WKWebView *)webView startURLSchemeTask:(id<WKURLSchemeTask>)task {
    NSData *body = [@"<!doctype html>" dataUsingEncoding:NSUTF8StringEncoding];
    [task didReceiveResponse:[[NSURLResponse alloc] initWithURL:task.request.URL MIMEType:@"text/html"
        expectedContentLength:(NSInteger)body.length textEncodingName:@"utf-8"]];
    [task didReceiveData:body];
    [task didFinish];
}
- (void)webView:(WKWebView *)webView stopURLSchemeTask:(id<WKURLSchemeTask>)task {}
- (void)webView:(WKWebView *)webView didFinishNavigation:(WKNavigation *)navigation {
    [webView evaluateJavaScript:@"localStorage.setItem('mahcode.servers.v1', JSON.stringify(["
        "{id:'first',name:'First fixture',baseUrl:'https://first.example.invalid'},"
        "{id:'fixture',name:'Active fixture',baseUrl:'http://127.0.0.1:4141',hasToken:true}"
        "])); localStorage.setItem('mahcode.selectedServer.v1', 'fixture');"
        completionHandler:^(id value, NSError *error) { self.saved = !error; }];
}
@end

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc != 2) return 1;
        SecTrustedApplicationRef trusted = NULL;
        SecAccessRef access = NULL;
        if (SecTrustedApplicationCreateFromPath(argv[1], &trusted)) return 2;
        NSArray *trustedApps = @[CFBridgingRelease(trusted)];
        if (SecAccessCreate(CFSTR("Migration fixture"), (__bridge CFArrayRef)trustedApps, &access)) return 3;
        NSDictionary *item = @{
            (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService: @"dev.mahcode.app",
            (__bridge id)kSecAttrAccount: @"mahcode.token.v1.fixture",
            (__bridge id)kSecValueData: [@"invented-simulator-token" dataUsingEncoding:NSUTF8StringEncoding],
            (__bridge id)kSecAttrAccess: CFBridgingRelease(access),
        };
        if (SecItemAdd((__bridge CFDictionaryRef)item, NULL)) return 4;
        [NSApplication sharedApplication];
        Seed *seed = [Seed new];
        WKWebViewConfiguration *config = [WKWebViewConfiguration new];
        [config setURLSchemeHandler:seed forURLScheme:@"mahcode-app"];
        WKWebView *view = [[WKWebView alloc] initWithFrame:CGRectZero configuration:config];
        view.navigationDelegate = seed;
        [view loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:@"mahcode-app://app/"]]];
        NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:8];
        while (!seed.saved && deadline.timeIntervalSinceNow > 0) {
            [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
        }
        // Allow the WebKit network process to flush the fixture.
        [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:3]];
        return seed.saved ? 0 : 5;
    }
}
