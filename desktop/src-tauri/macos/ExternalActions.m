#import <AppKit/AppKit.h>
#import <sys/mount.h>
#import <sys/stat.h>

// 只在用户明确选择复制时写入，不在通用剪贴板读取、监听或保存旧内容。
static BOOL writeSelection(NSPasteboard *board, NSURL *file, NSString *text) {
    [board clearContents];
    return text ? [board setString:text forType:NSPasteboardTypeString] : [board writeObjects:@[file]];
}

// 测试由 Rust 提供两个隔离目录。整个过程不获取通用剪贴板。
int FWTestPrivatePaste(const char *file, const char *destination, const char *text) {
    @autoreleasepool {
        NSPasteboard *board = [NSPasteboard pasteboardWithUniqueName];
        if (!board) return 1;
        @try {
            NSURL *url = [NSURL fileURLWithPath:@(file)];
            NSString *payload = @(text);
            if (!writeSelection(board, url, payload) ||
                ![[board stringForType:NSPasteboardTypeString] isEqualToString:payload] ||
                [board.types containsObject:NSPasteboardTypeFileURL]) return 2;
            if (!writeSelection(board, url, nil)) return 3;
            NSArray *items = [board readObjectsForClasses:@[NSURL.class]
                options:@{NSPasteboardURLReadingFileURLsOnlyKey:@YES}];
            if (items.count != 1 || ![items.firstObject isEqual:url]) return 4;
            return [NSFileManager.defaultManager copyItemAtURL:items.firstObject
                toURL:[NSURL fileURLWithPath:@(destination)] error:nil] ? 0 : 5;
        } @finally {
            [board releaseGlobally];
        }
    }
}

static BOOL localItem(NSURL *url) {
    struct statfs mount;
    struct stat file;
    if (!url.isFileURL || !url.fileSystemRepresentation ||
        statfs(url.fileSystemRepresentation, &mount) || !(mount.f_flags & MNT_LOCAL) ||
        lstat(url.fileSystemRepresentation, &file) || S_ISLNK(file.st_mode) ||
        (file.st_flags & SF_DATALESS)) return NO;
    NSNumber *alias = nil;
    return [url getResourceValue:&alias forKey:NSURLIsAliasFileKey error:nil] && !alias.boolValue;
}

// 只允许系统登记的本地处理器。凭据同时绑定应用包和实际可执行文件，旧路径或同名替代无效。
static NSString *handlerProof(NSURL *url) {
    if (!localItem(url) || ![url.pathExtension.lowercaseString isEqualToString:@"app"]) return nil;
    NSBundle *bundle = [NSBundle bundleWithURL:url];
    NSString *app = bundle.bundleIdentifier;
    if (!app.length || [app isEqualToString:NSBundle.mainBundle.bundleIdentifier] ||
        [@[@"com.apple.terminal", @"com.apple.scripteditor2", @"com.apple.automator",
           @"com.apple.shortcuts", @"com.googlecode.iterm2"] containsObject:app.lowercaseString]) return nil;
    NSURL *binary = bundle.executableURL;
    struct stat dir, exe;
    if (!localItem(binary) || lstat(url.fileSystemRepresentation, &dir)
        || lstat(binary.fileSystemRepresentation,&exe) || !S_ISREG(exe.st_mode)) return nil;
    return [NSString stringWithFormat:@"%@:%u:%llu:%lld:%llu:%lld:%ld", app, (unsigned)dir.st_dev,
        dir.st_ino, (long long)dir.st_birthtimespec.tv_sec, exe.st_ino,
        (long long)exe.st_ctimespec.tv_sec, exe.st_ctimespec.tv_nsec];
}

static NSArray<NSURL *> *handlers(NSURL *file) {
    if (@available(macOS 12.0, *)) {
        return [NSWorkspace.sharedWorkspace URLsForApplicationsToOpenURL:file];
    }
    return @[];
}

// 面板仅返回本次实际选中的应用凭据。取消时不会启动默认应用。
int FWChooseApplication(void *window, const char *path, bool canRemember, char *out, size_t size, bool *remember) {
    @autoreleasepool {
        NSWindow *owner = (__bridge NSWindow *)window;
        NSURL *file = [NSURL fileURLWithPath:@(path)];
        if (!owner.isKeyWindow || !localItem(file)) return 2;
        NSPopUpButton *menu = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0,0,340,28) pullsDown:NO];
        for (NSURL *app in handlers(file)) {
            NSString *proof = handlerProof(app);
            if (!proof) continue;
            NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:
                [NSString stringWithFormat:@"%@ (%@)",app.lastPathComponent, [NSBundle bundleWithURL:app].bundleIdentifier]
                action:nil keyEquivalent:@""];
            item.representedObject = proof;
            [menu.menu addItem:item];
        }
        if (!menu.numberOfItems) return 3;
        [menu selectItemAtIndex:0];
        NSAlert *picker = [NSAlert new];
        BOOL en = [NSLocale.preferredLanguages.firstObject hasPrefix:@"en"];
        picker.messageText = en ? @"Open with" : @"选择打开方式";
        picker.informativeText = file.lastPathComponent;
        picker.accessoryView = menu;
        [picker addButtonWithTitle: en ? @"Open" : @"打开"];
        [picker addButtonWithTitle: en ? @"Cancel" : @"取消"];
        picker.showsSuppressionButton = canRemember;
        picker.suppressionButton.state = NSControlStateValueOff;
        picker.suppressionButton.title = en ? @"Remember this format in FolderWeave" : @"在织档中记住此格式";
        if ([picker runModal] != NSAlertFirstButtonReturn) return 2;
        NSString *proof = menu.selectedItem.representedObject;
        if (![proof getCString:out maxLength:size encoding:NSUTF8StringEncoding]) return 3;
        *remember = canRemember && picker.suppressionButton.state == NSControlStateValueOn;
        return 0;
    }
}

typedef void (*FWDone)(void *, int);
@interface FWCopySource : NSObject<NSDraggingSource>
@property(nonatomic) FWDone done;
@property(nonatomic) void *context;
@end
static FWCopySource *activeDrag;
@implementation FWCopySource
- (NSDragOperation)allowedForContext:(NSDraggingContext)context {
    return context == NSDraggingContextOutsideApplication ? NSDragOperationCopy : NSDragOperationNone;
}
- (NSDragOperation)draggingSession:(NSDraggingSession *)session sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
    return [self allowedForContext:context];
}
- (BOOL)ignoreModifierKeysForDraggingSession:(NSDraggingSession *)session { return YES; }
- (void)draggingSession:(NSDraggingSession *)session endedAtPoint:(NSPoint)point operation:(NSDragOperation)op {
    if (activeDrag == self) {
        self.done(self.context, op == NSDragOperationCopy ? 0 : 2);
        activeDrag = nil;
    }
}
@end

// 仅当前窗口的按住左键手势能发起拖出，不合成鼠标事件。
static int startDrag(NSWindow *window, NSURL *file, void *context, FWDone done) {
    NSEvent *event = NSApp.currentEvent;
    if (activeDrag || !window.isKeyWindow || event.window != window ||
        !(NSEvent.pressedMouseButtons & 1) ||
        (event.type != NSEventTypeLeftMouseDragged && event.type != NSEventTypeLeftMouseDown)) return 2;
    NSView *view = window.contentView;
    NSPoint p = [view convertPoint:event.locationInWindow fromView:nil];
    NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:file];
    NSImage *image = [NSWorkspace.sharedWorkspace iconForFile:file.path];
    [item setDraggingFrame:NSMakeRect(p.x-16,p.y-16,32,32) contents:image];
    activeDrag = [FWCopySource new];
    activeDrag.done = done;
    activeDrag.context = context;
    if (![view beginDraggingSessionWithItems:@[item] event:event source:activeDrag]) {
        activeDrag = nil;
        return 2;
    }
    return -1;
}

// -1 表示系统已接收请求，完成时唯一一次回调；同步结果永不回调。
int FWDeliver(void *window, int action, const char *path, const char *payload, void *context, FWDone done) {
    @autoreleasepool {
        NSWindow *owner = (__bridge NSWindow *)window;
        if (!owner.isKeyWindow) return 2;
        NSURL *file = [NSURL fileURLWithPath:@(path)];
        if (!localItem(file)) return 1;
        if (action == 1 || action == 2)
            return writeSelection(NSPasteboard.generalPasteboard,file,action == 1 ? @(payload) : nil) ? 0 : 1;
        if (action == 3) return startDrag(owner,file,context,done);
        if (action != 4) return 1;
        NSNumber *package = nil;
        if (![file getResourceValue:&package forKey:NSURLIsPackageKey error:nil] || package.boolValue) return 1;
        NSWorkspace *workspace = NSWorkspace.sharedWorkspace;
        NSURL *app = nil;
        if (payload) {
            for (NSURL *candidate in handlers(file)) {
                if ([handlerProof(candidate) isEqualToString:@(payload)]) {
                    if (app) return 3;
                    app = candidate;
                }
            }
        } else {
            app = [workspace URLForApplicationToOpenURL:file];
        }
        if (!app || !handlerProof(app)) return 3;
        NSWorkspaceOpenConfiguration *config = [NSWorkspaceOpenConfiguration configuration];
        config.promptsUserIfNeeded = NO;
        [workspace openURLs:@[file] withApplicationAtURL:app configuration:config
            completionHandler:^(NSRunningApplication *running, NSError *error) {
                done(context, (running && !error) ? 0 : 1);
            }];
        return -1;
    }
}

int FWCopyPreviewPath(const char *text) {
    @autoreleasepool {
        return writeSelection(NSPasteboard.generalPasteboard,nil,@(text)) ? 0 : 1;
    }
}

// 不需要创建窗口或发起真实拖拽即可复核外部拖放授权和修饰键行为。
bool FWTestCopyOnlyDrag(void) {
    @autoreleasepool {
        FWCopySource *source = [FWCopySource new];
        return [source allowedForContext:NSDraggingContextOutsideApplication] == NSDragOperationCopy &&
            [source allowedForContext:NSDraggingContextWithinApplication] == NSDragOperationNone;
    }
}

// PDF 仅接收受检句柄读取的内存副本，不打开路径、不解析链接或运行交互动作。
// output 为 NULL 时只验证目标页是否可定位，供钉选时与实际渲染使用同一页树。
size_t FWExcerptPDF(const uint8_t *bytes, size_t length, uint32_t index,
                    uint32_t *count, uint8_t *output, size_t capacity) {
    @autoreleasepool {
        if (!bytes || !length || length > 64*1024*1024 || !count || !index) return 0;
        CGDataProviderRef provider = CGDataProviderCreateWithData(NULL, bytes, length, NULL);
        if (!provider) return 0;
        CGPDFDocumentRef doc = CGPDFDocumentCreateWithProvider(provider);
        CGDataProviderRelease(provider);
        if (!doc) return 0;
        CGColorSpaceRef space = NULL;
        CGContextRef context = NULL;
        CGImageRef image = NULL;
        @try {
            if (!CGPDFDocumentIsUnlocked(doc)) return 0;
            size_t pages = CGPDFDocumentGetNumberOfPages(doc);
            if (pages == 0 || pages > 10000) return 0;
            *count = (uint32_t)pages;
            if (index > pages) return 0;
            CGPDFPageRef page = CGPDFDocumentGetPage(doc, index);
            if (!page) return 0;
            CGRect crop = CGPDFPageGetBoxRect(page, kCGPDFCropBox);
            double w = crop.size.width, h = crop.size.height;
            if (!isfinite(w) || !isfinite(h) || !isfinite(crop.origin.x) || !isfinite(crop.origin.y)
                || w < 1 || h < 1 || w > 100000 || h > 100000) return 0;
            if (!output) return 1;
            double scale = 1600.0 / fmax(w, h);
            bool rotated = CGPDFPageGetRotationAngle(page) % 180 != 0;
            size_t width = (size_t)ceil(scale * (rotated ? h : w));
            size_t height = (size_t)ceil(scale * (rotated ? w : h));
            if (!width || !height || width > 1601 || height > 1601) return 0;
            space = CGColorSpaceCreateDeviceRGB();
            if (!space) return 0;
            context = CGBitmapContextCreate(NULL, width, height, 8, width*4, space, (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
            if (!context) return 0;
            CGRect bounds = CGRectMake(0, 0, width, height);
            CGContextSetRGBFillColor(context, 1, 1, 1, 1);
            CGContextFillRect(context, bounds);
            CGContextConcatCTM(context, CGPDFPageGetDrawingTransform(page, kCGPDFCropBox, bounds, 0, true));
            CGContextDrawPDFPage(context, page);
            image = CGBitmapContextCreateImage(context);
            if (!image) return 0;
            NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc] initWithCGImage:image];
            NSData *data = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
            if (!data.length || data.length > capacity) return 0;
            memcpy(output, data.bytes, data.length);
            return data.length;
        } @catch (NSException *exception) {
            return 0;
        } @finally {
            if (image) CGImageRelease(image);
            if (context) CGContextRelease(context);
            if (space) CGColorSpaceRelease(space);
            CGPDFDocumentRelease(doc);
        }
    }
}

#import <ImageIO/ImageIO.h>

// 由宿主受检句柄提供内存字节，不创建文件 URL，不将 EXIF 或 GPS 带到裁剪层。
size_t FWExcerptBitmap(const uint8_t *bytes, size_t length, uint8_t *out, size_t capacity) {
    @autoreleasepool {
        if (!bytes || !length || length > 64*1024*1024 || !out) return 0;
        NSData *input = [NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO];
        CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)input, NULL);
        if (!source) return 0;
        CGImageRef image = NULL;
        @try {
            if (CGImageSourceGetCount(source) != 1) return 0;
            NSDictionary *options = @{
                (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
                (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform: @YES,
                (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize: @3072,
            };
            image = CGImageSourceCreateThumbnailAtIndex(source, 0, (__bridge CFDictionaryRef)options);
            if (!image || CGImageGetWidth(image)>3072 || CGImageGetHeight(image)>3072) return 0;
            NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc] initWithCGImage:image];
            NSData *data = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
            if (!data.length || data.length > capacity) return 0;
            memcpy(out, data.bytes, data.length);
            return data.length;
        } @catch (NSException *exception) {
            return 0;
        } @finally {
            if (image) CGImageRelease(image);
            CFRelease(source);
        }
    }
}

// 仅在用户点选导入时创建临时接收区，不注册主窗口、不读取通用剪贴板。
bool FWLibraryDirectory(const char *path) {
    @autoreleasepool {
        struct stat file;
        return path && !lstat(path, &file) && S_ISDIR(file.st_mode)
            && localItem([NSURL fileURLWithFileSystemRepresentation:path isDirectory:YES relativeToURL:nil]);
    }
}

@interface FWLibraryDropView : NSView<NSWindowDelegate>
@property(nonatomic, strong) NSURL *chosen;
@end
@implementation FWLibraryDropView
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender {
    return (sender.draggingSourceOperationMask & NSDragOperationCopy) &&
        sender.draggingPasteboard.pasteboardItems.count == 1 ? NSDragOperationCopy : NSDragOperationNone;
}
- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender {
    if ([self draggingEntered:sender] != NSDragOperationCopy) return NO;
    NSArray<NSURL *> *files = [sender.draggingPasteboard readObjectsForClasses:@[NSURL.class]
        options:@{NSPasteboardURLReadingFileURLsOnlyKey: @YES}];
    NSURL *url = files.firstObject;
    if (files.count != 1 || !url.isFileURL || (url.host.length && ![url.host isEqual:@"localhost"]) ||
        !FWLibraryDirectory(url.fileSystemRepresentation)) return NO;
    self.chosen = url;
    [NSApp stopModalWithCode:NSModalResponseOK];
    return YES;
}
- (void)cancelOperation:(id)sender { [NSApp stopModalWithCode:NSModalResponseCancel]; }
- (BOOL)windowShouldClose:(NSWindow *)sender {
    [self cancelOperation:sender];
    return NO;
}
@end

int FWLibraryDrop(void *owner, char *buffer, size_t capacity) {
    @autoreleasepool {
        if (!owner || !buffer || !capacity || NSApp.modalWindow) return -1;
        NSWindow *window = (__bridge NSWindow *)owner;
        NSPanel *panel = [[NSPanel alloc] initWithContentRect:NSMakeRect(0,0,400,170)
            styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
            backing:NSBackingStoreBuffered defer:NO];
        panel.releasedWhenClosed = NO;
        panel.title = @"导入资料库";
        FWLibraryDropView *zone = [[FWLibraryDropView alloc] initWithFrame:panel.contentView.bounds];
        panel.contentView = zone;
        panel.delegate = zone;
        [zone registerForDraggedTypes:@[NSPasteboardTypeFileURL]];
        NSTextField *label = [NSTextField labelWithString:@"将一个本机文件夹拖到这里"];
        label.font = [NSFont systemFontOfSize:17 weight:NSFontWeightMedium];
        label.alignment = NSTextAlignmentCenter;
        label.frame = NSMakeRect(10,86,380,30);
        [zone addSubview:label];
        NSButton *button = [NSButton buttonWithTitle:@"取消" target:zone action:@selector(cancelOperation:)];
        button.frame = NSMakeRect(149,18,102,32);
        button.keyEquivalent = @"\e";
        [zone addSubview:button];
        [panel setFrameOrigin:NSMakePoint(NSMidX(window.frame)-200, NSMidY(window.frame)-85)];
        @try {
            if ([NSApp runModalForWindow:panel] != NSModalResponseOK) return 0;
            const char *path = zone.chosen.fileSystemRepresentation;
            if (!FWLibraryDirectory(path) || strlen(path) >= capacity) return -1;
            memcpy(buffer, path, strlen(path)+1);
            return 1;
        } @catch (NSException *exception) {
            return -1;
        } @finally {
            [zone unregisterDraggedTypes];
            [panel orderOut:nil];
            [panel close];
        }
    }
}

#import <CoreText/CoreText.h>

// 正文完全来自已审阅的纯文本行。CoreText 在内存中分页，不启动打印面板或加载链接。
size_t FWReportPDF(const uint8_t *input, size_t length, uint8_t *out, size_t capacity) {
    @autoreleasepool {
        if (!input || !length || length > 1048576 || !out || !capacity) return 0;
        NSString *source = [[NSString alloc] initWithBytes:input length:length encoding:NSUTF8StringEncoding];
        if (!source.length) return 0;
        NSMutableData *pdf = [NSMutableData data];
        CGRect page = CGRectMake(0, 0, 595, 842);
        CTFontRef font = NULL;
        CTFramesetterRef setter = NULL;
        CGPathRef path = NULL;
        CGDataConsumerRef consumer = NULL;
        CGContextRef context = NULL;
        CTFrameRef frame = NULL;
        @try {
            font = CTFontCreateWithName(CFSTR("PingFangSC-Regular"), 12, NULL);
            if (!font) return 0;
            NSAttributedString *body = [[NSAttributedString alloc] initWithString:source
                attributes:@{(__bridge NSString *)kCTFontAttributeName:(__bridge id)font}];
            setter = CTFramesetterCreateWithAttributedString((__bridge CFAttributedStringRef)body);
            path = CGPathCreateWithRect(CGRectInset(page, 44, 48), NULL);
            consumer = CGDataConsumerCreateWithCFData((__bridge CFMutableDataRef)pdf);
            if (!setter || !path || !consumer) return 0;
            context = CGPDFContextCreate(consumer, &page, NULL);
            if (!context) return 0;
            CFIndex position = 0;
            size_t pages = 0;
            while (position < (CFIndex)source.length) {
                if (++pages > 500 || pdf.length > capacity) return 0;
                frame = CTFramesetterCreateFrame(setter, CFRangeMake(position, 0), path, NULL);
                if (!frame) return 0;
                CFRange visible = CTFrameGetVisibleStringRange(frame);
                if (visible.location != position || visible.length <= 0) return 0;
                CGPDFContextBeginPage(context, NULL);
                CGContextSetTextMatrix(context, CGAffineTransformIdentity);
                CTFrameDraw(frame, context);
                CGPDFContextEndPage(context);
                position += visible.length;
                CFRelease(frame);
                frame = NULL;
            }
            CGPDFContextClose(context);
            if (!pdf.length || pdf.length > capacity) return 0;
            memcpy(out, pdf.bytes, pdf.length);
            return pdf.length;
        } @catch (NSException *exception) {
            return 0;
        } @finally {
            if (frame) CFRelease(frame);
            if (context) CGContextRelease(context);
            if (consumer) CGDataConsumerRelease(consumer);
            if (path) CGPathRelease(path);
            if (setter) CFRelease(setter);
            if (font) CFRelease(font);
        }
    }
}
