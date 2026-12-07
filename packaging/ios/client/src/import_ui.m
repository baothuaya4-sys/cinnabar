// The iOS app's resource import screen: shown instead of the game while the app has no carriers
// or vanilla resource pack. The player picks the zip written by packaging/ios/pack-assets.py in
// the Files app, assets_import.rs unpacks it, and the next launch starts the game.
//
// iOS lets a process call UIApplicationMain once and the game's event loop makes that call, so
// this screen owns the process until the app is closed and opened again.

#import <UIKit/UIKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

typedef void (*CinnabarImportProgress)(void *context, uint64_t done, uint64_t total);

// Implemented in assets_import.rs.
extern int cinnabar_ios_import_zip(const char *zipPath, CinnabarImportProgress progress,
                                   void *context, char *error, size_t errorLength);
// Why the import screen opened; implemented in assets_import.rs.
extern const char *cinnabar_ios_import_diagnosis(void);

/// Vietnamese for devices whose preferred language is Vietnamese, English otherwise.
static NSString *Localized(NSString *english, NSString *vietnamese) {
    NSString *language = [NSLocale preferredLanguages].firstObject;
    return [language hasPrefix:@"vi"] ? vietnamese : english;
}

@interface CinnabarImportViewController : UIViewController <UIDocumentPickerDelegate>
- (void)showDone:(uint64_t)done total:(uint64_t)total;
@end

@implementation CinnabarImportViewController {
    UILabel *_status;
    UIProgressView *_progress;
    UIButton *_pick;
    UIButton *_local;
    NSString *_localPath;
    UIButton *_close;
    BOOL _busy;
}

static void ImportProgress(void *context, uint64_t done, uint64_t total) {
    CinnabarImportViewController *controller = (__bridge CinnabarImportViewController *)context;
    dispatch_async(dispatch_get_main_queue(), ^{
        [controller showDone:done total:total];
    });
}

- (UILabel *)labelWithText:(NSString *)text size:(CGFloat)size weight:(UIFontWeight)weight
                     color:(UIColor *)color {
    UILabel *label = [[UILabel alloc] init];
    label.text = text;
    label.font = [UIFont systemFontOfSize:size weight:weight];
    label.textColor = color;
    label.textAlignment = NSTextAlignmentCenter;
    label.numberOfLines = 0;
    return label;
}

- (UIButton *)buttonWithTitle:(NSString *)title filled:(BOOL)filled action:(SEL)action {
    UIButtonConfiguration *configuration =
        filled ? [UIButtonConfiguration filledButtonConfiguration]
               : [UIButtonConfiguration borderedButtonConfiguration];
    configuration.title = title;
    configuration.cornerStyle = UIButtonConfigurationCornerStyleLarge;
    UIButton *button = [UIButton buttonWithConfiguration:configuration primaryAction:nil];
    [button addTarget:self action:action forControlEvents:UIControlEventTouchUpInside];
    return button;
}

- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = [UIColor colorWithRed:0.07 green:0.07 blue:0.09 alpha:1.0];
    UIColor *white = [UIColor whiteColor];
    UIColor *muted = [UIColor colorWithWhite:0.72 alpha:1.0];

    UILabel *title = [self labelWithText:Localized(@"Import game resources", @"Nhập tài nguyên game")
                                    size:26 weight:UIFontWeightBold color:white];
    UILabel *body = [self
        labelWithText:Localized(
                          @"Cinnabar needs your own copy of the Minecraft resources. On your "
                          @"computer run `make assets`, then `python packaging/ios/pack-assets.py`, "
                          @"and move the Cinnabar-assets.zip it writes to this device (AirDrop or "
                          @"iCloud Drive). Choose it below.",
                          @"Cinnabar cần tài nguyên Minecraft của chính bạn. Trên máy tính chạy "
                          @"`make assets`, rồi `python packaging/ios/pack-assets.py`, chuyển file "
                          @"Cinnabar-assets.zip tạo ra sang thiết bị này (AirDrop hoặc iCloud Drive) "
                          @"và chọn nó bên dưới.")
                 size:15 weight:UIFontWeightRegular color:muted];

    _pick = [self buttonWithTitle:Localized(@"Choose Cinnabar-assets.zip", @"Chọn Cinnabar-assets.zip")
                           filled:YES action:@selector(pickTapped)];
    UILabel *hint = [self
        labelWithText:Localized(@"Or copy the zip or IPA into Files > On My iPhone > Cinnabar, then "
                                @"come back here.",
                                @"Hoặc chép file zip/IPA vào Tệp > Trên iPhone > Cinnabar, rồi "
                                @"quay lại đây.")
                 size:13 weight:UIFontWeightRegular color:muted];
    _local = [self buttonWithTitle:@"" filled:YES action:@selector(localTapped)];
    _local.hidden = YES;
    _progress = [[UIProgressView alloc] initWithProgressViewStyle:UIProgressViewStyleDefault];
    _progress.hidden = YES;
    _status = [self labelWithText:@"" size:14 weight:UIFontWeightRegular color:muted];
    _close = [self buttonWithTitle:Localized(@"Close Cinnabar", @"Đóng Cinnabar") filled:NO
                            action:@selector(closeTapped)];
    _close.hidden = YES;
    UILabel *diagnosis = [self labelWithText:[NSString stringWithUTF8String:cinnabar_ios_import_diagnosis()]
                                        size:10 weight:UIFontWeightRegular
                                       color:[UIColor colorWithWhite:0.5 alpha:1.0]];
    diagnosis.font = [UIFont monospacedSystemFontOfSize:10 weight:UIFontWeightRegular];

    UIStackView *stack = [[UIStackView alloc]
        initWithArrangedSubviews:@[ title, body, _pick, hint, _local, _progress, _status, _close,
                                    diagnosis ]];
    stack.axis = UILayoutConstraintAxisVertical;
    stack.spacing = 14;
    stack.translatesAutoresizingMaskIntoConstraints = NO;

    UIScrollView *scroll = [[UIScrollView alloc] init];
    scroll.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:scroll];
    [scroll addSubview:stack];

    NSLayoutConstraint *preferredWidth = [stack.widthAnchor constraintEqualToConstant:480];
    preferredWidth.priority = UILayoutPriorityDefaultHigh;
    [NSLayoutConstraint activateConstraints:@[
        [scroll.topAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.topAnchor],
        [scroll.bottomAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.bottomAnchor],
        [scroll.leadingAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.leadingAnchor],
        [scroll.trailingAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.trailingAnchor],
        [stack.topAnchor constraintEqualToAnchor:scroll.contentLayoutGuide.topAnchor constant:24],
        [stack.bottomAnchor constraintEqualToAnchor:scroll.contentLayoutGuide.bottomAnchor
                                           constant:-24],
        [stack.centerXAnchor constraintEqualToAnchor:scroll.frameLayoutGuide.centerXAnchor],
        [stack.leadingAnchor constraintGreaterThanOrEqualToAnchor:scroll.frameLayoutGuide.leadingAnchor
                                                         constant:20],
        [stack.trailingAnchor constraintLessThanOrEqualToAnchor:scroll.frameLayoutGuide.trailingAnchor
                                                       constant:-20],
        preferredWidth,
    ]];
    [[NSNotificationCenter defaultCenter] addObserver:self
                                             selector:@selector(refreshLocal)
                                                 name:UIApplicationDidBecomeActiveNotification
                                               object:nil];
    [self refreshLocal];
}

/// Offers the newest zip or IPA in the app's Documents folder, which the Files app shows under
/// On My iPhone > Cinnabar. It needs no file picker.
- (void)refreshLocal {
    if (_busy) {
        return;
    }
    NSString *documents =
        NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, YES).firstObject;
    NSFileManager *manager = [NSFileManager defaultManager];
    NSString *newest = nil;
    NSDate *newestDate = nil;
    for (NSString *name in [manager contentsOfDirectoryAtPath:documents error:nil]) {
        NSString *extension = name.pathExtension.lowercaseString;
        if (![extension isEqualToString:@"zip"] && ![extension isEqualToString:@"ipa"]) {
            continue;
        }
        NSString *path = [documents stringByAppendingPathComponent:name];
        NSDate *date = [manager attributesOfItemAtPath:path error:nil].fileModificationDate;
        if (newest == nil || [date compare:newestDate] == NSOrderedDescending) {
            newest = path;
            newestDate = date;
        }
    }
    _localPath = newest;
    _local.hidden = newest == nil;
    if (newest != nil) {
        UIButtonConfiguration *configuration = _local.configuration;
        configuration.title = [NSString
            stringWithFormat:Localized(@"Import %@", @"Nhập %@"), newest.lastPathComponent];
        _local.configuration = configuration;
    }
}

- (void)localTapped {
    if (!_busy && _localPath != nil) {
        [self startImportAtPath:_localPath scopedURL:nil];
    }
}

- (void)pickTapped {
    if (_busy) {
        return;
    }
    // Open in place: the pack is large, and a copy would need the free space twice.
    UIDocumentPickerViewController *picker =
        [[UIDocumentPickerViewController alloc] initForOpeningContentTypes:@[ UTTypeItem ]
                                                                    asCopy:NO];
    picker.delegate = self;
    picker.allowsMultipleSelection = NO;
    [self presentViewController:picker animated:YES completion:nil];
}

- (void)closeTapped {
    exit(0);
}

- (void)documentPicker:(UIDocumentPickerViewController *)controller
    didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    NSURL *url = urls.firstObject;
    if (url != nil) {
        BOOL scoped = [url startAccessingSecurityScopedResource];
        [self startImportAtPath:url.path scopedURL:scoped ? url : nil];
    }
}

- (void)startImportAtPath:(NSString *)path scopedURL:(NSURL *)scopedURL {
    _busy = YES;
    _local.enabled = NO;
    _pick.enabled = NO;
    _close.hidden = YES;
    _progress.progress = 0;
    _progress.hidden = NO;
    _status.text = Localized(@"Importing… keep Cinnabar open.", @"Đang nhập… hãy giữ Cinnabar mở.");
    [UIApplication sharedApplication].idleTimerDisabled = YES;

    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        char error[1024] = {0};
        int result = cinnabar_ios_import_zip(path.fileSystemRepresentation, ImportProgress,
                                             (__bridge void *)self, error, sizeof error);
        [scopedURL stopAccessingSecurityScopedResource];
        NSString *message = [NSString stringWithUTF8String:error];
        dispatch_async(dispatch_get_main_queue(), ^{
            [self finishWithResult:result message:message];
        });
    });
}

- (void)showDone:(uint64_t)done total:(uint64_t)total {
    _progress.progress = total > 0 ? (float)((double)done / (double)total) : 0;
    _status.text = [NSString stringWithFormat:Localized(@"Importing… %llu / %llu MB",
                                                         @"Đang nhập… %llu / %llu MB"),
                                              done >> 20, total >> 20];
}

- (void)finishWithResult:(int)result message:(NSString *)message {
    _busy = NO;
    _local.enabled = YES;
    [UIApplication sharedApplication].idleTimerDisabled = NO;
    if (result == 0) {
        _progress.progress = 1;
        _status.text = Localized(@"Import complete. Close Cinnabar, then open it again to play.",
                                 @"Nhập xong. Hãy đóng Cinnabar rồi mở lại để chơi.");
        _close.hidden = NO;
        return;
    }
    _progress.hidden = YES;
    _pick.enabled = YES;
    _status.text = [NSString
        stringWithFormat:Localized(@"Import failed: %@", @"Nhập thất bại: %@"), message];
}

@end

@interface CinnabarImportSceneDelegate : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@end

@implementation CinnabarImportSceneDelegate

- (void)scene:(UIScene *)scene
    willConnectToSession:(UISceneSession *)session
                 options:(UISceneConnectionOptions *)connectionOptions {
    if (![scene isKindOfClass:[UIWindowScene class]]) {
        return;
    }
    self.window = [[UIWindow alloc] initWithWindowScene:(UIWindowScene *)scene];
    self.window.rootViewController = [[CinnabarImportViewController alloc] init];
    [self.window makeKeyAndVisible];
}

@end

@interface CinnabarImportAppDelegate : UIResponder <UIApplicationDelegate>
@end

@implementation CinnabarImportAppDelegate

// Takes the place of the bundle's game scene delegate, whose class only exists once the game's
// event loop runs.
- (UISceneConfiguration *)application:(UIApplication *)application
    configurationForConnectingSceneSession:(UISceneSession *)connectingSceneSession
                                   options:(UISceneConnectionOptions *)options {
    UISceneConfiguration *configuration =
        [[UISceneConfiguration alloc] initWithName:@"Import"
                                       sessionRole:connectingSceneSession.role];
    configuration.delegateClass = [CinnabarImportSceneDelegate class];
    return configuration;
}

@end

/// Runs the import screen. UIApplicationMain does not return.
void cinnabar_ios_run_import_ui(void) {
    @autoreleasepool {
        UIApplicationMain(0, NULL, nil, NSStringFromClass([CinnabarImportAppDelegate class]));
    }
}
