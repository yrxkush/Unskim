#import <Foundation/Foundation.h>
#import <WebKit/WebKit.h>

typedef void (*MdPdfCallback)(
    void *ctx,
    const uint8_t *pdf_bytes,
    size_t pdf_len,
    const char *error_utf8
);

static NSMutableSet *gActivePdfRenderers = nil;

@interface MdPdfRenderer : NSObject <WKNavigationDelegate>
@property (nonatomic, strong) WKWebView *webView;
@property (nonatomic, assign) MdPdfCallback callback;
@property (nonatomic, assign) void *ctx;
@property (nonatomic, assign) BOOL finished;
@property (nonatomic, assign) BOOL allowedInitialLoad;
@property (nonatomic, strong) NSTimer *timeoutTimer;
- (void)startWithHTML:(NSString *)html;
- (void)completeWithData:(NSData *)data error:(NSString *)errorMessage;
@end

@implementation MdPdfRenderer

- (void)startWithHTML:(NSString *)html {
    if (!gActivePdfRenderers) {
        gActivePdfRenderers = [[NSMutableSet alloc] init];
    }
    [gActivePdfRenderers addObject:self];

    WKWebViewConfiguration *config = [[WKWebViewConfiguration alloc] init];
    config.websiteDataStore = [WKWebsiteDataStore nonPersistentDataStore];
    // Guard with respondsToSelector so release linking under -nodefaultlibs never needs
    // compiler-rt's ___isPlatformVersionAtLeast helper emitted by @available().
    if ([config respondsToSelector:@selector(defaultWebpagePreferences)]) {
        WKWebpagePreferences *prefs = config.defaultWebpagePreferences;
        if ([prefs respondsToSelector:@selector(setAllowsContentJavaScript:)]) {
            prefs.allowsContentJavaScript = NO;
        }
    }

    // US Letter content box (8.5in x 11in at 72dpi, minus 0.5in margins visually handled by CSS).
    NSRect frame = NSMakeRect(0, 0, 612, 792);
    self.webView = [[WKWebView alloc] initWithFrame:frame configuration:config];
    self.webView.navigationDelegate = self;
    self.allowedInitialLoad = YES;

    __weak typeof(self) weakSelf = self;
    self.timeoutTimer = [NSTimer scheduledTimerWithTimeInterval:15.0
                                                        repeats:NO
                                                          block:^(NSTimer * _Nonnull timer) {
        (void)timer;
        [weakSelf completeWithData:nil error:@"Timed out while rendering PDF."];
    }];

    [self.webView loadHTMLString:html baseURL:nil];
}

- (void)webView:(WKWebView *)webView
decidePolicyForNavigationAction:(WKNavigationAction *)navigationAction
decisionHandler:(void (^)(WKNavigationActionPolicy))decisionHandler {
    (void)webView;
    NSURL *url = navigationAction.request.URL;
    // Allow strictly the initial about:blank load from loadHTMLString:baseURL:nil.
    if (self.allowedInitialLoad &&
        (url == nil || [url.absoluteString isEqualToString:@"about:blank"])) {
        self.allowedInitialLoad = NO;
        decisionHandler(WKNavigationActionPolicyAllow);
        return;
    }
    decisionHandler(WKNavigationActionPolicyCancel);
}

- (void)webView:(WKWebView *)webView didFinishNavigation:(WKNavigation *)navigation {
    (void)navigation;
    if (self.finished) {
        return;
    }
    if ([webView respondsToSelector:@selector(createPDFWithConfiguration:completionHandler:)]) {
        WKPDFConfiguration *pdfConfig = [[WKPDFConfiguration alloc] init];
        [webView createPDFWithConfiguration:pdfConfig
                          completionHandler:^(NSData * _Nullable pdfData, NSError * _Nullable error) {
            if (error != nil || pdfData == nil) {
                NSString *msg = error.localizedDescription ?: @"WebKit failed to generate PDF data.";
                [self completeWithData:nil error:msg];
                return;
            }
            [self completeWithData:pdfData error:nil];
        }];
    } else {
        [self completeWithData:nil error:@"Direct PDF export requires macOS 11 or later. Use Print (Shift+Cmd+P) instead."];
    }
}

- (void)webView:(WKWebView *)webView
didFailNavigation:(WKNavigation *)navigation
withError:(NSError *)error {
    (void)webView;
    (void)navigation;
    [self completeWithData:nil error:(error.localizedDescription ?: @"PDF HTML navigation failed.")];
}

- (void)webView:(WKWebView *)webView
didFailProvisionalNavigation:(WKNavigation *)navigation
withError:(NSError *)error {
    (void)webView;
    (void)navigation;
    [self completeWithData:nil error:(error.localizedDescription ?: @"PDF HTML load failed.")];
}

- (void)completeWithData:(NSData *)data error:(NSString *)errorMessage {
    if (self.finished) {
        return;
    }
    self.finished = YES;

    if (self.timeoutTimer) {
        [self.timeoutTimer invalidate];
        self.timeoutTimer = nil;
    }

    if (self.webView) {
        self.webView.navigationDelegate = nil;
        [self.webView stopLoading];
        self.webView = nil;
    }

    MdPdfCallback cb = self.callback;
    void *ctx = self.ctx;
    self.callback = NULL;
    self.ctx = NULL;

    if (cb != NULL) {
        if (data != nil) {
            cb(ctx, (const uint8_t *)data.bytes, (size_t)data.length, NULL);
        } else {
            const char *utf8 = errorMessage ? [errorMessage UTF8String] : "PDF export failed.";
            cb(ctx, NULL, 0, utf8);
        }
    }

    [gActivePdfRenderers removeObject:self];
}

@end

void md_render_html_to_pdf(
    const char *html_utf8,
    MdPdfCallback callback,
    void *ctx
) {
    if (!html_utf8 || !callback) {
        return;
    }
    NSString *html = [NSString stringWithUTF8String:html_utf8];
    if (!html) {
        callback(ctx, NULL, 0, "Invalid UTF-8 HTML payload for PDF export.");
        return;
    }
    dispatch_async(dispatch_get_main_queue(), ^{
        MdPdfRenderer *renderer = [[MdPdfRenderer alloc] init];
        renderer.callback = callback;
        renderer.ctx = ctx;
        [renderer startWithHTML:html];
    });
}
