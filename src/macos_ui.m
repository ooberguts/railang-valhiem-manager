#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <Security/Security.h>

typedef void (*RailangProgress)(void *, const char *);
extern char *railang_request(const char *, const char *, const char *, const char *, RailangProgress, void *);
extern void railang_free(char *);

static NSDictionary *Request(NSString *action, NSString *game, NSString *base, NSString *key,
                             RailangProgress progress, void *context) {
    char *reply = railang_request(action.UTF8String, game.UTF8String, base.UTF8String, key.UTF8String,
                                  progress, context);
    NSData *data = [[NSString stringWithUTF8String:reply] dataUsingEncoding:NSUTF8StringEncoding];
    railang_free(reply);
    NSDictionary *result = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
    return result ?: @{@"error": @"The manager could not read the result."};
}

static NSStackView *Stack(NSArray<NSView *> *views, NSUserInterfaceLayoutOrientation orientation) {
    NSStackView *stack = [NSStackView stackViewWithViews:views];
    stack.orientation = orientation;
    stack.alignment = orientation == NSUserInterfaceLayoutOrientationHorizontal
        ? NSLayoutAttributeCenterY : NSLayoutAttributeLeading;
    stack.spacing = 10;
    return stack;
}

@interface Manager : NSObject <NSApplicationDelegate, NSWindowDelegate, WKScriptMessageHandler, WKNavigationDelegate>
@property NSWindow *window;
@property WKWebView *view;
@property BOOL busy;
- (void)send:(NSDictionary *)result;
- (void)servers:(id)sender;
- (void)characters:(id)sender;
@end

static void Report(void *context, const char *line) {
    Manager *manager = (__bridge Manager *)context;
    NSString *message = [NSString stringWithUTF8String:line];
    dispatch_async(dispatch_get_main_queue(), ^{ [manager send:@{@"progress": message}]; });
}

@implementation Manager
- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    (void)notification;
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 1160, 800)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
        backing:NSBackingStoreBuffered defer:NO];
    self.window.title = @"Railang Valhiem Manager";
    self.window.minSize = NSMakeSize(520, 500);
    self.window.delegate = self;
    WKWebViewConfiguration *configuration = [[WKWebViewConfiguration alloc] init];
    [configuration.userContentController addScriptMessageHandler:self name:@"railang"];
    self.view = [[WKWebView alloc] initWithFrame:self.window.contentView.bounds configuration:configuration];
    self.view.navigationDelegate = self;
    self.window.contentView = self.view;
    [self.view loadHTMLString:Request(@"html", @"", @"", @"", NULL, NULL)[@"html"] baseURL:nil];

    NSMenu *menu = [[NSMenu alloc] init];
    NSMenuItem *appItem = [[NSMenuItem alloc] init];
    NSMenu *appMenu = [[NSMenu alloc] initWithTitle:self.window.title];
    [appMenu addItemWithTitle:@"Quit Railang Valhiem Manager" action:@selector(terminate:) keyEquivalent:@"q"];
    appItem.submenu = appMenu;
    [menu addItem:appItem];
    NSMenuItem *edit = [[NSMenuItem alloc] init];
    NSMenu *editMenu = [[NSMenu alloc] initWithTitle:@"Edit"];
    [editMenu addItemWithTitle:@"Cut" action:@selector(cut:) keyEquivalent:@"x"];
    [editMenu addItemWithTitle:@"Copy" action:@selector(copy:) keyEquivalent:@"c"];
    [editMenu addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
    [editMenu addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
    edit.submenu = editMenu;
    [menu addItem:edit];
    NSApp.mainMenu = menu;

    [self.window center];
    [self.window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
}

- (void)webView:(WKWebView *)webView decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))decisionHandler {
    (void)webView;
    BOOL local = [action.request.URL.absoluteString isEqualToString:@"about:blank"];
    decisionHandler(local ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}

- (void)send:(NSDictionary *)result {
    [self.view callAsyncJavaScript:@"window.receive(result)" arguments:@{@"result":result}
        inFrame:nil inContentWorld:WKContentWorld.pageWorld completionHandler:nil];
}

- (void)userContentController:(WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)message {
    (void)controller;
    if (self.busy || !message.frameInfo.isMainFrame || ![message.body isKindOfClass:NSString.class]) return;
    NSData *data = [message.body dataUsingEncoding:NSUTF8StringEncoding];
    NSDictionary *payload = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
    if (![payload isKindOfClass:NSDictionary.class]) return;
    for (NSString *field in @[@"action", @"game", @"base", @"key"]) {
        if (![payload[field] isKindOfClass:NSString.class]) return;
    }
    NSString *action = payload[@"action"];
    self.busy = YES;
    if ([action isEqualToString:@"servers"] || [action isEqualToString:@"characters"]) {
        if ([action isEqualToString:@"servers"]) [self servers:nil];
        else [self characters:nil];
        self.busy = NO;
        [self send:@{}];
        return;
    }
    if ([action hasPrefix:@"browse"]) {
        BOOL folder = [action isEqualToString:@"browseGame"];
        NSOpenPanel *panel = [NSOpenPanel openPanel];
        panel.canChooseDirectories = folder;
        panel.canChooseFiles = !folder;
        panel.treatsFilePackagesAsDirectories = folder;
        [panel beginSheetModalForWindow:self.window completionHandler:^(NSModalResponse response) {
            self.busy = NO;
            [self send:response == NSModalResponseOK ? @{@"path":panel.URL.path} : @{}];
        }];
        return;
    }
    // Character files are handled only by the native file picker and confirmation dialog.
    if (![@[@"defaults", @"snapshot", @"install", @"selected", @"import", @"packages", @"releases",
             @"update", @"modded", @"vanilla"] containsObject:action]) {
        self.busy = NO;
        [self send:@{@"error":@"Unknown action"}];
        return;
    }
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSDictionary *result = Request(action, payload[@"game"], payload[@"base"], payload[@"key"],
                                        Report, (__bridge void *)self);
        dispatch_async(dispatch_get_main_queue(), ^{
            self.busy = NO;
            if ([result[@"restart"] boolValue]) [NSApp terminate:nil];
            else [self send:result];
        });
    });
}

// Server details are stored locally; secrets are kept separately in the login Keychain.
- (NSMutableDictionary *)keychainQuery:(NSString *)identifier {
    return [@{(__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
              (__bridge id)kSecAttrService: @"com.ooberguts.railang-valheim.server",
              (__bridge id)kSecAttrAccount: identifier} mutableCopy];
}
- (NSString *)passwordFor:(NSString *)identifier {
    NSMutableDictionary *query = [self keychainQuery:identifier];
    query[(__bridge id)kSecReturnData] = @YES;
    CFTypeRef found = NULL;
    OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &found);
    if (status == errSecItemNotFound) return @"";
    if (status != errSecSuccess) return nil;
    NSData *data = CFBridgingRelease(found);
    return [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] ?: @"";
}
- (BOOL)savePassword:(NSString *)password identifier:(NSString *)identifier {
    NSMutableDictionary *query = [self keychainQuery:identifier];
    if (password.length == 0) {
        OSStatus status = SecItemDelete((__bridge CFDictionaryRef)query);
        return status == errSecSuccess || status == errSecItemNotFound;
    }
    NSData *data = [password dataUsingEncoding:NSUTF8StringEncoding];
    OSStatus status = SecItemUpdate((__bridge CFDictionaryRef)query,
        (__bridge CFDictionaryRef)@{(__bridge id)kSecValueData:data});
    if (status == errSecItemNotFound) {
        query[(__bridge id)kSecValueData] = data;
        status = SecItemAdd((__bridge CFDictionaryRef)query, NULL);
    }
    return status == errSecSuccess;
}
- (void)message:(NSString *)title detail:(NSString *)detail {
    NSAlert *alert = [[NSAlert alloc] init]; alert.messageText = title; alert.informativeText = detail;
    [alert runModal];
}
- (void)editServer:(NSDictionary *)existing list:(NSMutableArray *)list {
    NSString *identifier = existing[@"id"] ?: NSUUID.UUID.UUIDString;
    NSTextField *name = [NSTextField textFieldWithString:existing[@"name"] ?: @""];
    NSTextField *address = [NSTextField textFieldWithString:existing[@"address"] ?: @""];
    NSSecureTextField *password = [[NSSecureTextField alloc] initWithFrame:NSMakeRect(0, 0, 330, 24)];
    NSString *storedPassword = existing ? [self passwordFor:identifier] : @"";
    if (!storedPassword) { [self message:@"Keychain unavailable" detail:@"Could not read the stored password. Check Keychain access and try again."]; return; }
    password.stringValue = storedPassword;
    name.placeholderString = @"Server name"; address.placeholderString = @"IP or hostname:port, or join code";
    password.placeholderString = @"Optional password (saved in Keychain)";
    for (NSView *field in @[name, address, password]) [field.widthAnchor constraintEqualToConstant:330].active = YES;
    NSAlert *alert = [[NSAlert alloc] init]; alert.messageText = existing ? @"Edit server" : @"Add server";
    alert.informativeText = @"Save the address and an optional password for use in Valheim.";
    alert.accessoryView = Stack(@[name, address, password], NSUserInterfaceLayoutOrientationVertical);
    [alert addButtonWithTitle:@"Save"]; [alert addButtonWithTitle:@"Cancel"];
    if ([alert runModal] != NSAlertFirstButtonReturn) return;
    NSString *serverName = [name.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    NSString *serverAddress = [address.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (!serverName.length || !serverAddress.length) { [self message:@"Server not saved" detail:@"Enter a name and address or join code."]; return; }
    if (![self savePassword:password.stringValue identifier:identifier]) { [self message:@"Server not saved" detail:@"Keychain could not save the password. Check Keychain access and try again."]; return; }
    NSDictionary *server = @{@"id":identifier, @"name":serverName, @"address":serverAddress};
    if (existing) [list replaceObjectAtIndex:[list indexOfObject:existing] withObject:server]; else [list addObject:server];
    [NSUserDefaults.standardUserDefaults setObject:list forKey:@"savedServers"];
}
- (void)servers:(id)sender {
    (void)sender;
    NSMutableArray *list = [[NSUserDefaults.standardUserDefaults arrayForKey:@"savedServers"] mutableCopy] ?: [NSMutableArray array];
    while (YES) {
        NSPopUpButton *menu = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 0, 340, 26) pullsDown:NO];
        for (NSDictionary *server in list) [menu addItemWithTitle:[NSString stringWithFormat:@"%@ — %@", server[@"name"], server[@"address"]]];
        NSAlert *alert = [[NSAlert alloc] init]; alert.messageText = @"Saved servers";
        alert.informativeText = @"Copy the address or password, then paste it into Valheim’s Join Game screen.";
        alert.accessoryView = menu;
        [alert addButtonWithTitle:@"Add"]; [alert addButtonWithTitle:@"Edit"]; [alert addButtonWithTitle:@"Copy address"];
        [alert addButtonWithTitle:@"Copy password"]; [alert addButtonWithTitle:@"Delete"]; [alert addButtonWithTitle:@"Done"];
        NSModalResponse response = [alert runModal];
        if (response == NSAlertFirstButtonReturn) { [self editServer:nil list:list]; continue; }
        NSInteger index = menu.indexOfSelectedItem;
        if (response == NSAlertFirstButtonReturn + 5 || response == NSModalResponseCancel) break;
        if (index < 0 || (NSUInteger)index >= list.count) continue;
        NSDictionary *server = list[(NSUInteger)index];
        if (response == NSAlertFirstButtonReturn + 1) [self editServer:server list:list];
        else if (response == NSAlertFirstButtonReturn + 2 || response == NSAlertFirstButtonReturn + 3) {
            NSString *value = response == NSAlertFirstButtonReturn + 2 ? server[@"address"] : [self passwordFor:server[@"id"]];
            if (!value) { [self message:@"Keychain unavailable" detail:@"Could not read the stored password."]; continue; }
            if (!value.length) { [self message:@"Nothing to copy" detail:@"No password is stored for this server."]; continue; }
            NSPasteboard *pasteboard = NSPasteboard.generalPasteboard; [pasteboard clearContents]; [pasteboard setString:value forType:NSPasteboardTypeString];
            [self send:@{@"progress":@"Copied. Paste into Valheim."}]; break;
        } else if (response == NSAlertFirstButtonReturn + 4) {
            if (![self savePassword:@"" identifier:server[@"id"]]) { [self message:@"Could not delete server" detail:@"Keychain could not remove its password."]; continue; }
            [list removeObjectAtIndex:(NSUInteger)index]; [NSUserDefaults.standardUserDefaults setObject:list forKey:@"savedServers"];
        }
    }
}
- (void)characters:(id)sender {
    (void)sender;
    NSOpenPanel *panel = [NSOpenPanel openPanel]; panel.canChooseFiles = YES; panel.canChooseDirectories = NO;
    panel.message = @"Choose a local character save. Close Valheim first. Move cloud saves to local in Valheim before editing.";
    NSArray *locations = @[@"Library/Application Support/IronGate/Valheim/characters_local", @"Library/Application Support/unity.IronGate.Valheim/characters_local", @"Library/Application Support/com.coffeestain.Valheim/characters_local"];
    for (NSString *location in locations) { NSString *path = [NSHomeDirectory() stringByAppendingPathComponent:location]; if ([NSFileManager.defaultManager fileExistsAtPath:path]) { panel.directoryURL = [NSURL fileURLWithPath:path]; break; } }
    if ([panel runModal] != NSModalResponseOK) return;
    NSString *path = panel.URL.path;
    NSDictionary *result = Request(@"character-name", @"", @"", path, NULL, NULL);
    if (result[@"error"]) { [self message:@"Could not read character" detail:result[@"error"]]; return; }
    NSTextField *field = [NSTextField textFieldWithString:result[@"name"]]; field.frame = NSMakeRect(0, 0, 320, 24);
    NSAlert *alert = [[NSAlert alloc] init]; alert.messageText = @"Rename character";
    alert.informativeText = @"Close Valheim before saving. A backup is created in the manager’s Application Support folder.";
    alert.accessoryView = field; [alert addButtonWithTitle:@"Rename"]; [alert addButtonWithTitle:@"Cancel"];
    if ([alert runModal] != NSAlertFirstButtonReturn) return;
    NSData *json = [NSJSONSerialization dataWithJSONObject:@{@"path":path, @"name":field.stringValue} options:0 error:NULL];
    result = Request(@"character-rename", @"", @"", [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding], NULL, NULL);
    if (result[@"error"]) [self message:@"Could not rename character" detail:result[@"error"]];
    else [self message:@"Character renamed" detail:[NSString stringWithFormat:@"Backup: %@", result[@"backup"]]];
}
- (BOOL)windowShouldClose:(NSWindow *)sender { (void)sender; return !self.busy; }
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)app { (void)app; return YES; }
- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)app {
    (void)app;
    return self.busy ? NSTerminateCancel : NSTerminateNow;
}
@end

void railang_run_window(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        Manager *manager = [[Manager alloc] init];
        app.delegate = manager;
        [app run];
    }
}
