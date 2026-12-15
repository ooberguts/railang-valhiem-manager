#import <AppKit/AppKit.h>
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

@interface Manager : NSObject <NSApplicationDelegate, NSWindowDelegate, NSTableViewDataSource, NSTableViewDelegate, NSTextFieldDelegate>
@property NSWindow *window;
@property NSTextField *game;
@property NSTextField *base;
@property NSTextField *loader;
@property NSTextField *status;
@property NSTableView *table;
@property NSButton *selected;
@property NSButton *armory;
@property NSProgressIndicator *progress;
@property NSMutableArray<NSControl *> *controls;
@property NSArray<NSDictionary *> *rows;
@property BOOL busy;
@end

static void Report(void *context, const char *line) {
    Manager *manager = (__bridge Manager *)context;
    NSString *message = [NSString stringWithUTF8String:line];
    dispatch_async(dispatch_get_main_queue(), ^{ manager.status.stringValue = message; });
}

@implementation Manager
- (NSButton *)button:(NSString *)title action:(SEL)action {
    NSButton *button = [NSButton buttonWithTitle:title target:self action:action];
    [self.controls addObject:button];
    return button;
}

- (NSStackView *)pathRow:(NSString *)title field:(NSTextField *)field action:(SEL)action {
    NSTextField *label = [NSTextField labelWithString:title];
    [label.widthAnchor constraintEqualToConstant:72].active = YES;
    [field setContentHuggingPriority:NSLayoutPriorityDefaultLow forOrientation:NSLayoutConstraintOrientationHorizontal];
    [field setContentCompressionResistancePriority:NSLayoutPriorityDefaultLow forOrientation:NSLayoutConstraintOrientationHorizontal];
    return Stack(@[label, field, [self button:@"Browse…" action:action]], NSUserInterfaceLayoutOrientationHorizontal);
}

- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    (void)notification;
    self.controls = [NSMutableArray array];
    self.rows = @[];
    NSDictionary *defaults = Request(@"defaults", @"", @"", @"", NULL, NULL);
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 835, 610)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
        backing:NSBackingStoreBuffered defer:NO];
    self.window.title = @"Railang Valhiem Manager";
    self.window.minSize = NSMakeSize(775, 500);
    self.window.delegate = self;

    NSTextField *heading = [NSTextField labelWithString:@"Fimbulsaga Mod Manager"];
    heading.font = [NSFont systemFontOfSize:26 weight:NSFontWeightSemibold];
    NSTextField *version = [NSTextField labelWithString:[NSString stringWithFormat:@"v%@", defaults[@"version"] ?: @""]];
    version.textColor = NSColor.secondaryLabelColor;
    NSStackView *title = Stack(@[heading, version], NSUserInterfaceLayoutOrientationHorizontal);

    self.game = [NSTextField textFieldWithString:defaults[@"game"] ?: @""];
    self.base = [NSTextField textFieldWithString:@""];
    self.game.delegate = self;
    self.base.delegate = self;
    self.base.placeholderString = @"Optional client ZIP";
    [self.controls addObjectsFromArray:@[self.game, self.base]];
    NSStackView *gameRow = [self pathRow:@"Valheim" field:self.game action:@selector(browseGame:)];
    NSStackView *baseRow = [self pathRow:@"Client ZIP" field:self.base action:@selector(browseBase:)];
    self.loader = [NSTextField labelWithString:@""];
    self.loader.textColor = NSColor.secondaryLabelColor;
    self.loader.lineBreakMode = NSLineBreakByTruncatingMiddle;

    self.table = [[NSTableView alloc] initWithFrame:NSZeroRect];
    self.table.usesAlternatingRowBackgroundColors = YES;
    self.table.style = NSTableViewStyleInset;
    self.table.rowHeight = 23;
    self.table.delegate = self;
    self.table.dataSource = self;
    NSArray<NSArray *> *columns = @[
        @[@"name", @"Mod", @190], @[@"installed", @"Installed", @180],
        @[@"target", @"Target", @88], @[@"source", @"Source", @235]
    ];
    for (NSArray *definition in columns) {
        NSTableColumn *column = [[NSTableColumn alloc] initWithIdentifier:definition[0]];
        column.title = definition[1];
        column.width = [definition[2] doubleValue];
        [self.table addTableColumn:column];
    }
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSZeroRect];
    scroll.hasVerticalScroller = YES;
    scroll.hasHorizontalScroller = YES;
    scroll.borderType = NSBezelBorder;
    scroll.documentView = self.table;
    [scroll.heightAnchor constraintGreaterThanOrEqualToConstant:145].active = YES;

    NSButton *install = [self button:@"Install / update all" action:@selector(install:)];
    install.bezelColor = NSColor.controlAccentColor;
    self.selected = [self button:@"Install / update selected" action:@selector(installSelected:)];
    self.armory = [self button:@"Import Armory ZIP…" action:@selector(importArmory:)];
    self.armory.hidden = YES;
    NSStackView *installActions = Stack(@[install, self.selected, [self button:@"Refresh" action:@selector(refresh:)],
        self.armory], NSUserInterfaceLayoutOrientationHorizontal);
    NSStackView *appActions = Stack(@[[self button:@"Play modded" action:@selector(playModded:)],
        [self button:@"Play vanilla" action:@selector(playVanilla:)],
        [self button:@"Packages folder" action:@selector(packages:)],
        [self button:@"Update app" action:@selector(update:)]], NSUserInterfaceLayoutOrientationHorizontal);

    NSStackView *extraActions = Stack(@[[self button:@"Servers…" action:@selector(servers:)],
        [self button:@"Local characters…" action:@selector(characters:)]], NSUserInterfaceLayoutOrientationHorizontal);

    self.progress = [[NSProgressIndicator alloc] initWithFrame:NSZeroRect];
    self.progress.style = NSProgressIndicatorStyleSpinning;
    self.progress.displayedWhenStopped = NO;
    self.progress.controlSize = NSControlSizeSmall;
    self.status = [NSTextField labelWithString:@""];
    self.status.lineBreakMode = NSLineBreakByTruncatingTail;
    NSStackView *status = Stack(@[self.progress, self.status], NSUserInterfaceLayoutOrientationHorizontal);

    NSStackView *layout = Stack(@[title, gameRow, baseRow, self.loader, scroll, installActions,
        appActions, extraActions, status], NSUserInterfaceLayoutOrientationVertical);
    layout.translatesAutoresizingMaskIntoConstraints = NO;
    NSView *content = self.window.contentView;
    [content addSubview:layout];
    [NSLayoutConstraint activateConstraints:@[
        [layout.topAnchor constraintEqualToAnchor:content.topAnchor constant:20],
        [layout.bottomAnchor constraintEqualToAnchor:content.bottomAnchor constant:-20],
        [layout.leadingAnchor constraintEqualToAnchor:content.leadingAnchor constant:22],
        [layout.trailingAnchor constraintEqualToAnchor:content.trailingAnchor constant:-22],
        [gameRow.widthAnchor constraintEqualToAnchor:layout.widthAnchor],
        [baseRow.widthAnchor constraintEqualToAnchor:layout.widthAnchor],
        [self.loader.widthAnchor constraintEqualToAnchor:layout.widthAnchor],
        [scroll.widthAnchor constraintEqualToAnchor:layout.widthAnchor],
        [status.widthAnchor constraintEqualToAnchor:layout.widthAnchor],
    ]];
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
    [self refresh:nil];
}

- (NSInteger)numberOfRowsInTableView:(NSTableView *)tableView {
    (void)tableView;
    return (NSInteger)self.rows.count;
}

- (NSView *)tableView:(NSTableView *)tableView viewForTableColumn:(NSTableColumn *)column row:(NSInteger)row {
    (void)tableView;
    NSString *value = self.rows[(NSUInteger)row][column.identifier];
    NSTextField *field = [NSTextField labelWithString:value ?: @""];
    field.lineBreakMode = NSLineBreakByTruncatingTail;
    field.toolTip = value;
    return field;
}

- (void)tableViewSelectionDidChange:(NSNotification *)notification {
    (void)notification;
    [self updateSelection];
}

- (void)updateSelection {
    self.selected.enabled = !self.busy && self.table.selectedRow >= 0;
}

- (void)showSnapshot:(NSDictionary *)snapshot {
    self.rows = snapshot[@"rows"] ?: @[];
    self.loader.stringValue = snapshot[@"error"] ?: [NSString stringWithFormat:@"BepInEx %@  ·  %@",
        [snapshot[@"loader"] boolValue] ? @"present" : @"missing", snapshot[@"base"]];
    self.loader.toolTip = self.loader.stringValue;
    self.armory.hidden = [self.rows indexOfObjectPassingTest:^BOOL(NSDictionary *row, NSUInteger i, BOOL *stop) {
        (void)i;
        (void)stop;
        return [row[@"key"] caseInsensitiveCompare:@"FimbulArmory"] == NSOrderedSame;
    }] == NSNotFound;
    [self.table reloadData];
    [self updateSelection];
}

- (void)setWorking:(BOOL)working {
    self.busy = working;
    for (NSControl *control in self.controls) control.enabled = !working;
    self.table.enabled = !working;
    [self updateSelection];
    if (working) [self.progress startAnimation:nil];
    else [self.progress stopAnimation:nil];
}

- (void)start:(NSString *)action key:(NSString *)key refresh:(BOOL)refresh {
    if (self.busy) return;
    [self.window makeFirstResponder:nil];
    NSString *game = self.game.stringValue;
    NSString *base = self.base.stringValue;
    [self setWorking:YES];
    self.status.stringValue = @"Working…";
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSDictionary *result = Request(action, game, base, key, Report, (__bridge void *)self);
        BOOL isSnapshot = [action isEqualToString:@"snapshot"];
        NSDictionary *snapshot = isSnapshot ? result
            : (refresh ? Request(@"snapshot", game, base, @"", NULL, NULL) : nil);
        dispatch_async(dispatch_get_main_queue(), ^{
            [self setWorking:NO];
            if ([result[@"restart"] boolValue]) {
                [NSApp terminate:nil];
                return;
            }
            if (snapshot) [self showSnapshot:snapshot];
            NSString *error = isSnapshot ? nil : result[@"error"];
            if (error) {
                self.status.stringValue = error;
                NSAlert *alert = [[NSAlert alloc] init];
                alert.messageText = @"Could not complete the action";
                alert.informativeText = error;
                [alert beginSheetModalForWindow:self.window completionHandler:nil];
            } else if ([self.status.stringValue isEqualToString:@"Working…"]) {
                self.status.stringValue = @"";
            }
        });
    });
}

- (void)chooseFolder:(BOOL)folder completion:(void (^)(NSString *))completion {
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.canChooseDirectories = folder;
    panel.canChooseFiles = !folder;
    panel.treatsFilePackagesAsDirectories = folder;
    [panel beginSheetModalForWindow:self.window completionHandler:^(NSModalResponse response) {
        if (response == NSModalResponseOK) completion(panel.URL.path);
    }];
}

- (void)browseGame:(id)sender {
    (void)sender;
    [self chooseFolder:YES completion:^(NSString *path) { self.game.stringValue = path; [self refresh:nil]; }];
}
- (void)browseBase:(id)sender {
    (void)sender;
    [self chooseFolder:NO completion:^(NSString *path) { self.base.stringValue = path; [self refresh:nil]; }];
}
- (void)importArmory:(id)sender {
    (void)sender;
    [self chooseFolder:NO completion:^(NSString *path) { [self start:@"import" key:path refresh:YES]; }];
}
- (void)refresh:(id)sender { (void)sender; [self start:@"snapshot" key:@"" refresh:YES]; }
- (void)install:(id)sender { (void)sender; [self start:@"install" key:@"" refresh:YES]; }
- (void)installSelected:(id)sender {
    (void)sender;
    NSInteger row = self.table.selectedRow;
    if (row >= 0) [self start:@"selected" key:self.rows[(NSUInteger)row][@"key"] refresh:YES];
}
- (void)packages:(id)sender { (void)sender; [self start:@"packages" key:@"" refresh:NO]; }
- (void)update:(id)sender { (void)sender; [self start:@"update" key:@"" refresh:NO]; }
- (void)playModded:(id)sender { (void)sender; [self start:@"modded" key:@"" refresh:NO]; }
- (void)playVanilla:(id)sender { (void)sender; [self start:@"vanilla" key:@"" refresh:NO]; }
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
            self.status.stringValue = @"Copied. Paste into Valheim."; break;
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
