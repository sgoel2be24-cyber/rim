"""Writes the linker stubs in scripts/sdk: which system library each symbol lives in.
Only needed for building on Linux. On a Mac, Xcode's command line tools have the real ones."""
import pathlib
root = pathlib.Path(__file__).parent / "sdk"
FRAMEWORKS = {
    "CoreFoundation": "CFRelease CFRetain CFArrayGetCount CFArrayGetValueAtIndex CFMachPortCreateRunLoopSource CFRunLoopGetMain CFRunLoopAddSource kCFRunLoopCommonModes CFStringCreateWithCString CFEqual CFDataGetBytePtr",
    "CoreGraphics": "CGEventCreate CGEventGetLocation CGEventCreateKeyboardEvent CGEventCreateScrollWheelEvent2 CGEventSetFlags CGEventPost CGEventSourceFlagsState CGEventSourceButtonState CGEventSourceKeyState CGEventSourceSecondsSinceLastEventType CGEventTapCreate CGEventTapEnable CGAssociateMouseAndMouseCursorPosition CGWarpMouseCursorPosition CGMainDisplayID CGGetOnlineDisplayList CGDisplayIsBuiltin CGGetDisplaysWithPoint CGSetDisplayTransferByFormula CGDisplayRestoreColorSyncSettings",
    "CoreAudio": "AudioObjectHasProperty AudioObjectGetPropertyData AudioObjectSetPropertyData",
    "ApplicationServices": "AXIsProcessTrusted AXIsProcessTrustedWithOptions AXUIElementCreateApplication AXUIElementSetMessagingTimeout AXUIElementCopyAttributeValue AXUIElementSetAttributeValue AXValueCreate AXValueGetValue",
    "AppKit": "NSWorkspaceDidWakeNotification NSApplicationWillTerminateNotification NSPasteboardTypeString",
    "Foundation": "NSRunLoopCommonModes",
    "WebKit": "", "JavaScriptCore": "", "Security": "", "CoreVideo": "", "CoreData": "", "CoreText": "", "CoreImage": "", "CloudKit": "", "QuartzCore": "",
}
# macOS keeps the binary under Versions/A; two of them use another letter.
VERSION = {"AppKit": "C", "Foundation": "C"}
OBJC = "objc_msgSend objc_msgSend_stret objc_msgSendSuper_stret objc_msgSend_fpret objc_msgSendSuper objc_retain objc_release objc_autorelease objc_retainAutoreleasedReturnValue objc_claimAutoreleasedReturnValue objc_retainAutoreleaseReturnValue objc_autoreleaseReturnValue objc_autoreleasePoolPush objc_autoreleasePoolPop objc_alloc objc_allocWithZone objc_opt_self objc_getClass objc_getMetaClass objc_lookUpClass objc_getProtocol objc_allocateClassPair objc_registerClassPair objc_disposeClassPair objc_exception_throw objc_begin_catch objc_end_catch objc_exception_rethrow objc_terminate __objc_personality_v0 _objc_empty_cache sel_registerName sel_getName class_getName class_getSuperclass class_getInstanceMethod class_getInstanceVariable class_getInstanceSize class_addMethod class_addIvar class_addProtocol class_conformsToProtocol class_isMetaClass class_respondsToSelector object_getClass object_getClassName object_setClass method_getTypeEncoding method_getImplementation ivar_getOffset ivar_getTypeEncoding protocol_getMethodDescription protocol_getName protocol_isEqual objc_initWeak objc_destroyWeak objc_loadWeakRetained objc_copyWeak objc_moveWeak objc_retainBlock objc_debug_autoreleasepoolpage_child_offset"

def tbd(path, install, symbols):
    path.parent.mkdir(parents=True, exist_ok=True)
    s = ", ".join("_" + x for x in symbols.split())
    path.write_text("--- !tapi-tbd\ntbd-version: 4\ntargets: [ x86_64-macos, arm64-macos ]\n"
        f"install-name: '{install}'\ncurrent-version: 1\n"
        + (f"exports:\n  - targets: [ x86_64-macos, arm64-macos ]\n    symbols: [ {s} ]\n" if s else "") + "...\n")

for n, s in FRAMEWORKS.items():
    tbd(root / f"System/Library/Frameworks/{n}.framework/{n}.tbd", f"/System/Library/Frameworks/{n}.framework/Versions/{VERSION.get(n, 'A')}/{n}", s)
tbd(root / "usr/lib/libobjc.tbd", "/usr/lib/libobjc.A.dylib", OBJC)
tbd(root / "usr/lib/libiconv.tbd", "/usr/lib/libiconv.2.dylib", "iconv iconv_open iconv_close")
