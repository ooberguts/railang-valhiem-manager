#import <AppKit/AppKit.h>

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

    self.progress = [[NSProgressIndicator alloc] initWithFrame:NSZeroRect];
    self.progress.style = NSProgressIndicatorStyleSpinning;
    self.progress.displayedWhenStopped = NO;
    self.progress.controlSize = NSControlSizeSmall;
    self.status = [NSTextField labelWithString:@""];
    self.status.lineBreakMode = NSLineBreakByTruncatingTail;
    NSStackView *status = Stack(@[self.progress, self.status], NSUserInterfaceLayoutOrientationHorizontal);

    NSStackView *layout = Stack(@[title, gameRow, baseRow, self.loader, scroll, installActions,
        appActions, status], NSUserInterfaceLayoutOrientationVertical);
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
