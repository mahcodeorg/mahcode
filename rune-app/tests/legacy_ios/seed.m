#import <Security/Security.h>
#import <UIKit/UIKit.h>
#import <WebKit/WebKit.h>

// This simulator-only fixture is installed under the production ID in a fresh test device.
@interface Fixture : UIResponder <UIApplicationDelegate, WKURLSchemeHandler, WKNavigationDelegate>
@property(nonatomic, strong) UIWindow *window;
@property(nonatomic, strong) WKWebView *web;
@end

@implementation Fixture
- (BOOL)application:(UIApplication *)application didFinishLaunchingWithOptions:(NSDictionary *)options {
    NSDictionary *token = @{
        (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrAccount: @"capacitor-storage_mahcode.token.v1.fixture",
        (__bridge id)kSecValueData: [@"invented-simulator-token" dataUsingEncoding:NSUTF8StringEncoding],
        (__bridge id)kSecAttrAccessible: (__bridge id)kSecAttrAccessibleWhenUnlocked,
    };
    OSStatus status = SecItemAdd((__bridge CFDictionaryRef)token, NULL);
    if (status != errSecSuccess) {
        NSLog(@"Simulator fixture keychain status: %d", (int)status);
        return NO;
    }
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    [config setURLSchemeHandler:self forURLScheme:@"capacitor"];
    self.web = [[WKWebView alloc] initWithFrame:CGRectZero configuration:config];
    self.web.navigationDelegate = self;
    self.window = [[UIWindow alloc] initWithFrame:UIScreen.mainScreen.bounds];
    self.window.rootViewController = [UIViewController new];
    self.window.rootViewController.view = self.web;
    [self.window makeKeyAndVisible];
    [self.web loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:@"capacitor://localhost/"]]];
    return YES;
}
- (void)webView:(WKWebView *)webView startURLSchemeTask:(id<WKURLSchemeTask>)task {
    NSData *body = [@"<!doctype html><meta charset=utf-8>" dataUsingEncoding:NSUTF8StringEncoding];
    [task didReceiveResponse:[[NSURLResponse alloc] initWithURL:task.request.URL MIMEType:@"text/html"
        expectedContentLength:(NSInteger)body.length textEncodingName:@"utf-8"]];
    [task didReceiveData:body];
    [task didFinish];
}
- (void)webView:(WKWebView *)webView stopURLSchemeTask:(id<WKURLSchemeTask>)task {}
- (void)webView:(WKWebView *)webView didFinishNavigation:(WKNavigation *)navigation {
    NSString *script = @"localStorage.setItem('mahcode.servers.v1', JSON.stringify(["
        "{id:'first',name:'First fixture',baseUrl:'https://first.example.invalid'},"
        "{id:'fixture',name:'Active fixture',baseUrl:'http://127.0.0.1:4141',hasToken:true,rememberToken:true}"
        "])); localStorage.setItem('mahcode.selectedServer.v1', 'fixture');";
    [webView evaluateJavaScript:script completionHandler:^(id value, NSError *error) {
        if (error) return;
        NSString *file = [NSHomeDirectory() stringByAppendingPathComponent:@"Documents/legacy-seeded"];
        [@"ready" writeToFile:file atomically:YES encoding:NSUTF8StringEncoding error:NULL];
    }];
}
@end

int main(int argc, char **argv) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass(Fixture.class));
    }
}
